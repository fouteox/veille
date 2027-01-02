<?php

declare(strict_types=1);

namespace Veille\Laravel\Recorders;

use DateTimeZone;
use Illuminate\Console\Application as Artisan;
use Illuminate\Console\Events\CommandFinished;
use Illuminate\Console\Events\CommandStarting;
use Illuminate\Console\Events\ScheduledBackgroundTaskFinished;
use Illuminate\Console\Events\ScheduledTaskFailed;
use Illuminate\Console\Events\ScheduledTaskFinished;
use Illuminate\Console\Events\ScheduledTaskStarting;
use Illuminate\Console\Scheduling\Event as Task;
use Illuminate\Console\Scheduling\Schedule;
use Illuminate\Contracts\Config\Repository;
use Illuminate\Contracts\Foundation\Application;
use Illuminate\Support\Facades\Context;
use Illuminate\Support\Str;
use Throwable;
use Veille\Entries\EntryKind;
use Veille\Entries\ScheduleAnnouncement;
use Veille\Entries\TaskNames;
use Veille\Entries\TraceContext;
use Veille\Masking\MessageMasker;
use Veille\Recorders\EntryTracker;

/** The scheduled tasks, and when each must run next. */
final class ScheduleRecorder
{
    private bool $listening = false;

    /** Set by these commands, before any of their tasks. */
    private TaskNames $names;

    public function __construct(
        private readonly EntryTracker $tracker,
        private readonly Application $app,
    ) {}

    /** The other events come only after these commands. A request, which rarely calls them, does not pay for the rest. */
    public function register(SafeDispatcher $events): void
    {
        $events->listen(CommandStarting::class, function (CommandStarting $event) use ($events): void {
            if (! in_array($event->command, ['schedule:run', 'schedule:finish'], true)) {
                return;
            }
            $this->listen($events);
            $environment = (string) $this->app->environment();
            $schedule = $this->app->make(Schedule::class);
            // Laravel never runs the others here.
            $tasks = array_filter($schedule->events(), static fn (Task $task): bool => $task->runsInEnvironment($environment));
            $this->names = new TaskNames;
            foreach ($tasks as $task) {
                $this->names->add(self::name($task), $this->when($task));
            }
            if ($event->command === 'schedule:run') {
                $this->announce($tasks);
            } else {
                $this->startInBackground($schedule, $event->input->getArgument('id'));
            }
        });
    }

    private function listen(SafeDispatcher $events): void
    {
        if ($this->listening) {
            return;
        }
        $this->listening = true;
        $events->listen(ScheduledTaskStarting::class, fn (ScheduledTaskStarting $event) => $this->start($event->task));
        $events->listen(ScheduledTaskFinished::class, $this->finished(...));
        $events->listen(ScheduledTaskFailed::class, $this->failed(...));
        $events->listen(ScheduledBackgroundTaskFinished::class, fn (ScheduledBackgroundTaskFinished $event) => $this->finish($event->task));
        $events->listen(CommandFinished::class, $this->stopped(...));
    }

    /** An error between two tasks, like a condition that fails, stops the next ones. Laravel reports it only after this. */
    private function stopped(CommandFinished $event): void
    {
        if ($event->command === 'schedule:run' && $event->exitCode !== 0 && $this->tracker->current === null) {
            $scheduler = $this->tracker->begin(EntryKind::Command, 'artisan schedule:run');
            $this->tracker->discard();
            $this->tracker->follow($scheduler);
        }
    }

    /**
     * Another process ends the tasks that run in the background. The entry opens before their "after" callbacks,
     * which may fail: Laravel then announces nothing more, and the end of the process finishes the entry.
     */
    private function startInBackground(Schedule $schedule, mixed $mutexName): void
    {
        $task = array_find($schedule->events(), static fn (Task $task): bool => $task->runInBackground && $task->mutexName() === $mutexName);
        if ($task !== null) {
            $this->start($task, TraceContext::fromArray(Context::getHidden(JobRecorder::CONTEXT)));
        }
    }

    /** @param ?TraceContext $trace that of the process which started this task in the background */
    private function start(Task $task, ?TraceContext $trace = null): void
    {
        if ($this->tracker->interruptFor($task)) {
            $this->tracker->begin(EntryKind::Task, $this->fullName($task), $trace)->background = $task->runInBackground;
        }
    }

    private function finished(ScheduledTaskFinished $event): void
    {
        if (! $this->tracker->isRunning($event->task)) {
            return;
        }
        if ($event->task->skippedBecauseOverlapping || $event->task->runInBackground) {
            // Still running elsewhere, it did nothing. In the background, it has only started.
            $this->tracker->discard();
        }
        $this->finish($event->task);
    }

    /**
     * Laravel then announces a failed exit code with an exception that quotes the command and its arguments. The
     * entry is already sent.
     */
    private function finish(Task $task): void
    {
        if ($this->tracker->isRunning($task)) {
            // Laravel leaves the exit code empty until the end of the task.
            $this->tracker->resume(($task->exitCode ?? 0) === 0 ? 200 : 500);
        }
    }

    private function failed(ScheduledTaskFailed $event): void
    {
        if ($this->tracker->isRunning($event->task)) {
            $this->tracker->report($event->exception);
            $this->tracker->resume(500);
        }
        $this->tracker->settle($event->exception);
    }

    /**
     * Lets Veille notice the task that does not come.
     *
     * @param  array<Task>  $tasks
     */
    private function announce(array $tasks): void
    {
        $announcement = new ScheduleAnnouncement;
        $down = $this->app->isDownForMaintenance();
        foreach ($tasks as $task) {
            // Laravel will not run these: nobody must wait for them.
            if ($down && ! $task->runsInMaintenanceMode()) {
                continue;
            }
            try {
                $announcement->add($this->fullName($task), $task->nextRunDate()->getTimestamp());
            } catch (Throwable) {
                // A date that does not exist, like February 31, disables a task. The others still count.
            }
        }
        $this->tracker->announce($announcement);
    }

    /** With its schedule when others have the same name. */
    private function fullName(Task $task): string
    {
        return $this->names->of(self::name($task), $this->when($task));
    }

    /** Its cron expression, and its time zone unless it has that of the others. */
    private function when(Task $task): string
    {
        $zone = $task->timezone instanceof DateTimeZone ? $task->timezone->getName() : $task->timezone;
        $config = $this->app->make(Repository::class);

        return $zone === $config->get('app.schedule_timezone', $config->get('app.timezone')) ? $task->expression : trim("$task->expression $zone");
    }

    /**
     * The name given by the application, masked as it may come from a loop on its customers. Otherwise the
     * command, without its arguments: a password may be among them.
     */
    private static function name(Task $task): string
    {
        $name = $task->description;
        if (is_string($name) && $name !== '') {
            return class_exists($name) ? $name : MessageMasker::mask($name);
        }
        if (! is_string($task->command)) {
            return 'unnamed task';
        }
        // Only the first word is read: "artisan" may also be an argument.
        $command = Str::chopStart($task->command, Artisan::formatCommandString(''));
        if (preg_match('~^[\w:./-]++(?=\s|$)~', $command, $match) !== 1) {
            return 'system command';
        }

        return $command === $task->command ? basename($match[0]) : 'artisan '.$match[0];
    }
}
