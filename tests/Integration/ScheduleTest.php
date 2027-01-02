<?php

declare(strict_types=1);

use Illuminate\Support\Carbon;
use Veille\Entries\EntryKind;
use Veille\Entries\Flag;
use Veille\Tests\Support\Application;
use Veille\Tests\Support\Frame;
use Veille\Tests\Support\Frames;

// "php artisan schedule:run" with the tasks of workbench/routes/console.php, some of which run in the background.

beforeEach(function () {
    $this->application = new Application;
    $this->application->artisan('schedule:run')->mustRun();
    $this->application->received(fn (Frames $frames): bool => $frames->entries(EntryKind::Task)->count() >= 13);
    $this->frames = $this->application->settle(milliseconds: 1000);
    $this->tasks = $this->frames->entries(EntryKind::Task);
});

afterEach(fn () => $this->application->stop());

it('sends the tasks that ran, with their real results and without their arguments', function () {
    expect($this->tasks->rows('label', 'status', 'exception_class', 'query_count', 'flags'))->toEqualCanonicalizing([
        ['artisan about', 200, '', 0, Flag::KEPT],
        ['artisan missing:command (* * * * *)', 500, '', 0, Flag::KEPT],
        ['artisan report', 500, '', 0, Flag::KEPT],
        ['system command', 200, '', 0, Flag::KEPT],
        ['env', 200, '', 0, Flag::KEPT],
        ['Workbench\App\Jobs\Silent', 200, '', 0, Flag::KEPT],
        ['cleaning of [email]', 200, '', 2, Flag::KEPT],
        ['unnamed task', 500, '', 0, Flag::KEPT],
        ['export', 500, 'LogicException', 0, Flag::KEPT | Flag::EXCEPTION],
        ['sending', 500, 'LogicException', 0, Flag::KEPT | Flag::EXCEPTION | Flag::BACKGROUND],
        // Their result is known only at their end, in another process.
        ['rotation', 200, '', 0, Flag::KEPT | Flag::BACKGROUND],
        ['artisan missing:background (* * * * *)', 500, '', 0, Flag::KEPT | Flag::BACKGROUND],
        ['backup', 500, 'LogicException', 0, Flag::KEPT | Flag::EXCEPTION | Flag::BACKGROUND],
    ])->and($this->application->veille->bytes())->not->toContain(CANARY);
});

it('announces all the tasks of this machine, due or not, with their next date', function () {
    $announcement = $this->frames->schedule();
    $minute = Carbon::createFromTimestamp(intdiv($announcement->int('start_us'), 1_000_000))->startOfMinute();
    $next = $minute->copy()->addMinute()->getTimestamp();
    $expected = $this->tasks->toBase()->mapWithKeys(fn (Frame $task): array => [$task->text('label') => $next])->all();

    $nextYear = $minute->copy()->addYear()->startOfYear()->getTimestamp();
    $expected = [
        ...$expected,
        'running' => $next,
        'refused' => $next,
        'rare' => $nextYear,
        'artisan missing:command (0 0 1 1 *)' => $nextYear,
        'artisan missing:background (0 0 1 1 *)' => $nextYear,
    ];

    expect($announcement->tasks())->toEqualCanonicalizing($expected)->toHaveKeys(array_keys($expected));
});

it('follows a task in its jobs and its commands, even in the background', function () {
    $labels = $this->tasks->toBase()->mapWithKeys(fn (Frame $task): array => [$task->id('trace_id') => $task->text('label')]);
    $followed = fn (EntryKind $kind): array => $this->frames->entries($kind)
        ->map(fn (Frame $entry): array => [$labels[$entry->id('trace_id')], ...$entry->get('label', 'status', 'exception_class')])->all();

    expect($followed(EntryKind::Job))->toBe([['Workbench\App\Jobs\Silent', 'Workbench\App\Jobs\Silent', 200, '']])
        ->and($followed(EntryKind::Command))->toEqualCanonicalizing([
            ['artisan about', 'artisan about', 200, ''],
            ['artisan report', 'artisan report', 500, 'LogicException'],
            ['backup', 'artisan about', 200, ''],
        ])
        // The task already counts them.
        ->and($this->frames->entries(EntryKind::Command)->every(fn (Frame $command): bool => $command->has(Flag::COUNTED)))->toBeTrue();
});
