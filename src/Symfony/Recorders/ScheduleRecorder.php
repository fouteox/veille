<?php

declare(strict_types=1);

namespace Veille\Symfony\Recorders;

use DateTimeImmutable;
use Override;
use Psr\Clock\ClockInterface;
use Symfony\Component\EventDispatcher\EventDispatcherInterface;
use Symfony\Component\EventDispatcher\EventSubscriberInterface;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\Event\AbstractWorkerMessageEvent;
use Symfony\Component\Messenger\Event\WorkerMessageReceivedEvent;
use Symfony\Component\Messenger\Event\WorkerStartedEvent;
use Symfony\Component\Scheduler\Event\FailureEvent;
use Symfony\Component\Scheduler\Event\PostRunEvent;
use Symfony\Component\Scheduler\Event\PreRunEvent;
use Symfony\Component\Scheduler\Generator\MessageContext;
use Symfony\Component\Scheduler\Messenger\ScheduledStamp;
use Symfony\Component\Scheduler\Schedule;
use Symfony\Component\Scheduler\ScheduleProviderInterface;
use Symfony\Component\Scheduler\Trigger\AbstractDecoratedTrigger;
use Symfony\Component\Scheduler\Trigger\CronExpressionTrigger;
use Symfony\Component\Scheduler\Trigger\ExcludeTimeOfDayTrigger;
use Symfony\Component\Scheduler\Trigger\ExcludeTimeTrigger;
use Symfony\Component\Scheduler\Trigger\PeriodicalTrigger;
use Symfony\Component\Scheduler\Trigger\StaticMessageProvider;
use Symfony\Component\Scheduler\Trigger\TriggerInterface;
use Throwable;
use Veille\Entries\ScheduleAnnouncement;
use Veille\Entries\TaskNames;
use Veille\Recorders\EntryTracker;
use Veille\Symfony\MessageName;

/** Tells when each scheduled task must run next, so that Veille notices the one that does not come. */
final class ScheduleRecorder implements EventSubscriberInterface
{
    /** How Symfony names the transport of a schedule. */
    private const string TRANSPORT = 'scheduler_';

    /** What the application may listen to from a schedule. Before Symfony 8.2, its listeners go to the dispatcher of the application. */
    private const array EVENTS = [PreRunEvent::class, PostRunEvent::class, FailureEvent::class];

    private int $minute = 0;

    private TaskNames $names;

    /** @var array<array-key, mixed> names of the transports that this worker reads */
    private array $transports = [];

    /** @var ?array<string, Schedule> */
    private ?array $read = null;

    /** @param iterable<string, ScheduleProviderInterface> $schedules by name, all those of the application: another worker may run some of them */
    public function __construct(
        private readonly SafeTracker $tracker,
        private readonly iterable $schedules,
        private readonly ?ClockInterface $clock,
        private readonly EventDispatcherInterface $dispatcher,
    ) {
        $this->names = new TaskNames;
    }

    #[Override]
    public static function getSubscribedEvents(): array
    {
        return [
            WorkerStartedEvent::class => 'started',
            // Before JobRecorder: the task does not count the time that this takes.
            WorkerMessageReceivedEvent::class => ['received', 4097],
        ];
    }

    /** Whether this message comes from the scheduler itself. It may send it to a queue, whose worker then has a job. */
    public static function isTask(AbstractWorkerMessageEvent $event): bool
    {
        $context = $event->getEnvelope()->last(ScheduledStamp::class)?->messageContext;

        return $context !== null && $event->getReceiverName() === self::TRANSPORT.$context->name;
    }

    /** The name of the entry of this task. */
    public function name(Envelope $task): string
    {
        $context = $task->last(ScheduledStamp::class)?->messageContext;

        return $this->names->of(MessageName::of($task), $context === null ? '' : self::words($context->trigger));
    }

    public function started(WorkerStartedEvent $event): void
    {
        $this->transports = $event->getWorker()->getMetadata()->getTransportNames();
        if (array_any($this->transports, static fn (mixed $name): bool => is_string($name) && str_starts_with($name, self::TRANSPORT))) {
            $this->tracker->record(function (EntryTracker $tracker): void {
                foreach ($this->schedules() as $schedule) {
                    if ($schedule->getState() !== null) {
                        // This one remembers its last run: the tasks whose time has passed come now, with their own dates.
                        return;
                    }
                }
                $this->announce($tracker, $this->now());
            });
        }
    }

    public function received(WorkerMessageReceivedEvent $event): void
    {
        if (self::isTask($event)) {
            $this->tracker->record(fn (EntryTracker $tracker) => $this->announce(
                $tracker,
                // When it had to run: a long task delays the next ones, which are not missed.
                $event->getEnvelope()->last(ScheduledStamp::class)->messageContext->triggeredAt ?? $this->now(),
            ));
        }
    }

    /** @return array<string, Schedule> */
    private function schedules(): array
    {
        if ($this->read === null) {
            $read = [];
            $before = $this->listeners();
            foreach ($this->schedules as $name => $provider) {
                try {
                    $read[$name] = $provider->getSchedule();
                    if (in_array(self::TRANSPORT.$name, $this->transports, true) && $this->listeners() !== $before && $provider->getSchedule() === $read[$name]) {
                        // The application keeps this one: Symfony will run it, and nothing will add its listeners again.
                        $before = $this->listeners();
                    }
                } catch (Throwable) {
                    // It may read a database. The others are still watched.
                }
                $this->keepOnly($before);
            }
            $this->read = $read;
        }

        return $this->read;
    }

    /** @return list<list<array{callable, int}>> those of each event, in their order, with their priorities */
    private function listeners(): array
    {
        return array_map(function (string $event): array {
            $listeners = [];
            $priority = PHP_INT_MAX;
            foreach ($this->dispatcher->getListeners($event) as $listener) {
                // For one that is there several times, Symfony gives a single priority, which must not change the order.
                $listeners[] = [$listener, $priority = min($priority, $this->dispatcher->getListenerPriority($event, $listener) ?? 0)];
            }

            return $listeners;
        }, self::EVENTS);
    }

    /**
     * Symfony reads by itself the schedules that it runs: a listener added by both would run twice.
     *
     * @param  list<list<array{callable, int}>>  $before  those of each event
     */
    private function keepOnly(array $before): void
    {
        foreach ($this->listeners() as $index => $listeners) {
            if ($listeners === $before[$index]) {
                continue;
            }
            // All of them: removing one also removes those equal to it, which another schedule may have added.
            foreach ($listeners as [$listener]) {
                $this->dispatcher->removeListener(self::EVENTS[$index], $listener);
            }
            foreach ($before[$index] as [$listener, $priority]) {
                $this->dispatcher->addListener(self::EVENTS[$index], $listener, $priority);
            }
        }
    }

    private function now(): DateTimeImmutable
    {
        return $this->clock?->now() ?? new DateTimeImmutable;
    }

    private function announce(EntryTracker $tracker, DateTimeImmutable $date): void
    {
        $minute = intdiv($date->getTimestamp(), 60);
        if ($minute === $this->minute) {
            return;
        }
        $this->minute = $minute;
        $this->names = new TaskNames;
        $tasks = [];
        foreach ($this->schedules() as $name => $schedule) {
            foreach ($schedule->getRecurringMessages() as $task) {
                $provider = $task->getProvider();
                // The other providers run the code of the application.
                if (! $provider instanceof StaticMessageProvider) {
                    continue;
                }
                $trigger = $task->getTrigger();
                foreach ($provider->getMessages(new MessageContext($name, $task->getId(), $trigger, $date)) as $message) {
                    $tasks[] = [$message = MessageName::of($message), $trigger];
                    $this->names->add($message, self::words($trigger));
                }
            }
        }
        $announcement = new ScheduleAnnouncement((float) $date->format('U.u'));
        foreach ($tasks as [$name, $trigger]) {
            $next = self::isKnownAhead($trigger) ? $trigger->getNextRunDate($date) : null;
            if ($next !== null) {
                $announcement->add($this->names->of($name, self::words($trigger)), $next->getTimestamp());
            }
        }
        $tracker->announce($announcement);
    }

    /** The cron expression or the period. A trigger of the application may say anything, even a number that changes. */
    private static function words(TriggerInterface $trigger): string
    {
        $trigger = $trigger instanceof AbstractDecoratedTrigger ? $trigger->inner() : $trigger;

        return $trigger instanceof CronExpressionTrigger || $trigger::class === PeriodicalTrigger::class ? (string) $trigger : '';
    }

    /**
     * Every worker finds the same dates for a cron expression. A period starts with its worker, a jitter is random, and a
     * trigger of the application may count its calls.
     */
    private static function isKnownAhead(TriggerInterface $trigger): bool
    {
        if (! $trigger instanceof AbstractDecoratedTrigger) {
            return $trigger instanceof CronExpressionTrigger;
        }

        return $trigger->inner() instanceof CronExpressionTrigger
            && array_all(iterator_to_array($trigger->decorators(), false), static fn (TriggerInterface $decorator): bool => $decorator instanceof ExcludeTimeTrigger || $decorator instanceof ExcludeTimeOfDayTrigger);
    }
}
