<?php

declare(strict_types=1);

use Illuminate\Console\Events\CommandStarting;
use Illuminate\Console\Events\ScheduledBackgroundTaskFinished;
use Illuminate\Console\Events\ScheduledTaskFinished;
use Illuminate\Console\Events\ScheduledTaskStarting;
use Illuminate\Console\Scheduling\Event as Task;
use Illuminate\Console\Scheduling\Schedule as Scheduler;
use Illuminate\Support\Facades\Schedule;
use Symfony\Component\Console\Input\ArrayInput;
use Symfony\Component\Console\Input\InputArgument;
use Symfony\Component\Console\Input\InputDefinition;
use Symfony\Component\Console\Output\NullOutput;
use Veille\Entries\EntryKind;

it('does not announce the tasks that wait for the end of the maintenance', function () {
    config(['app.maintenance.driver' => 'array']);
    Schedule::call(fn () => null)->name('stopped');
    Schedule::call(fn () => null)->name('urgent')->evenInMaintenanceMode();
    app()->maintenanceMode()->activate([]);

    event(new CommandStarting('schedule:run', new ArrayInput([]), new NullOutput));

    expect($this->frames()->schedule()->tasks())->toHaveKey('urgent')->not->toHaveKey('stopped');
});

it('adds their schedule to the tasks that have the same name', function () {
    config(['app.schedule_timezone' => 'America/Halifax']);
    Schedule::swap(new Scheduler('America/Halifax'));
    Schedule::command('reports:send --daily')->dailyAt('02:00');
    Schedule::command('reports:send --monthly')->monthly();
    Schedule::command('reports:send --elsewhere')->hourly()->environments('elsewhere');
    Schedule::command('cache:prune')->daily();
    Schedule::command('cache:prune')->hourly()->environments('elsewhere');
    Schedule::command('queue:prune-batches --hours=1')->daily();
    Schedule::command('queue:prune-batches --hours=2')->daily();
    Schedule::call(fn () => null)->name('digest')->dailyAt('09:00');
    Schedule::call(fn () => null)->name('digest')->dailyAt('09:00')->timezone('Europe/Paris');

    event(new CommandStarting('schedule:run', new ArrayInput([]), new NullOutput));
    foreach (array_filter(Schedule::events(), static fn (Task $task): bool => $task->runsInEnvironment('testing')) as $task) {
        event(new ScheduledTaskStarting($task));
        $task->exitCode = 0;
        event(new ScheduledTaskFinished($task, 0.1));
    }

    $frames = $this->frames();
    expect(array_keys($frames->schedule()->tasks()))->toBe($names = [
        'artisan reports:send (0 2 * * *)',
        'artisan reports:send (0 0 1 * *)',
        'artisan cache:prune',
        'artisan queue:prune-batches',
        'digest (0 9 * * *)',
        'digest (0 9 * * * Europe/Paris)',
    ])->and($frames->entries(EntryKind::Task)->rows('label'))->toEqualCanonicalizing(array_map(static fn (string $name): array => [$name], [...$names, 'artisan queue:prune-batches']));
});

it('finishes a task in the background when its process has another environment', function () {
    Schedule::swap(new Scheduler);
    $task = Schedule::command('backup')->runInBackground()->environments('elsewhere');

    event(new CommandStarting('schedule:finish', new ArrayInput(['id' => $task->mutexName()], new InputDefinition([new InputArgument('id')])), new NullOutput));
    $task->exitCode = 0;
    event(new ScheduledBackgroundTaskFinished($task));

    expect($this->frames()->entries(EntryKind::Task)->rows('label', 'status'))->toBe([['artisan backup', 200]]);
});
