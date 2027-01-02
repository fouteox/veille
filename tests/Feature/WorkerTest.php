<?php

declare(strict_types=1);

use Illuminate\Console\Events\CommandFinished;
use Illuminate\Console\Events\CommandStarting;
use Illuminate\Console\Events\ScheduledTaskFinished;
use Illuminate\Console\Scheduling\Schedule;
use Illuminate\Database\Eloquent\ModelNotFoundException;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Foundation\Auth\User;
use Illuminate\Queue\CallQueuedClosure;
use Illuminate\Queue\Events\JobProcessed;
use Illuminate\Queue\Events\JobProcessing;
use Illuminate\Queue\Events\JobTimedOut;
use Illuminate\Queue\TimeoutExceededException;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\Artisan;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Event;
use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Queue;
use Illuminate\Support\Facades\Route;
use Illuminate\Support\Facades\Schema;
use Symfony\Component\Console\Input\ArrayInput;
use Symfony\Component\Console\Output\NullOutput;
use Veille\Entries\Entry;
use Veille\Entries\EntryKind;
use Veille\Recorders\EntryTracker;
use Veille\Tests\Support\Frame;
use Workbench\App\Jobs\DeclaresFailure;
use Workbench\App\Jobs\FailsAlways;
use Workbench\App\Jobs\FailsTwice;
use Workbench\App\Jobs\Nested;
use Workbench\App\Jobs\WelcomesUser;

// A worker of the queue in the process of the test, on the queue of the database.

beforeEach(function () {
    config(['queue.default' => 'database', 'queue.connections.database.connection' => null]);
    Schema::create('jobs', function (Blueprint $table) {
        $table->id();
        $table->string('queue');
        $table->longText('payload');
        $table->unsignedSmallInteger('attempts');
        $table->unsignedInteger('reserved_at')->nullable();
        $table->unsignedInteger('available_at');
        $table->unsignedInteger('created_at');
    });
    config(['queue.failed.driver' => 'null']);
});

function emptyQueue(): void
{
    // The worker counts the memory of the whole process, with what the other tests left in it.
    Artisan::call('queue:work', ['connection' => 'database', '--stop-when-empty' => true, '--sleep' => 0, '--memory' => 1024]);
}

it('goes back to the request that calls a worker', function () {
    Route::get('/cron', function () {
        Queue::push(new Nested);
        Queue::push(new FailsAlways);
        emptyQueue();
        DB::select('select 1');

        return 'ok';
    });

    $this->visit('/cron')->assertOk();

    // The error of a job is not one of the request, although the worker reports it once more.
    $entries = $this->frames()->entries();
    expect($entries->rows('label', 'status', 'exception_class'))->toBe([
        [Nested::class, 200, ''],
        [FailsAlways::class, 500, RuntimeException::class],
        [FailsAlways::class, 500, RuntimeException::class],
        ['GET /cron', 200, ''],
    ]);
    $request = $entries->entries(EntryKind::Request)->sole();
    expect($this->frames()->of($request)->isNotEmpty())->toBeTrue();
});

it('still sees the jobs of a worker after those whose failure fails', function () {
    // More than the entries that may be nested.
    Collection::times(20, fn () => Queue::push(new FailsTwice));
    Queue::push(new Nested);

    emptyQueue();

    expect($this->frames()->entries()->rows('label', 'status', 'exception_class'))->toBe([
        ...array_fill(0, 20, [FailsTwice::class, 500, RuntimeException::class]),
        [Nested::class, 200, ''],
    ]);
});

it('goes back to what follows the request that runs a job after its response', function (Closure $run) {
    Route::get('/cron', function () use ($run) {
        defer(function () use ($run) {
            $run();
            report(new DomainException('Refused'));
        });

        return 'ok';
    });

    $this->visit('/cron')->assertOk();

    expect($this->frames()->entries()->rows('label', 'status', 'exception_class'))->toBe([
        ['GET /cron', 200, ''],
        [Nested::class, 200, ''],
        ['GET /cron', Entry::ERROR_ONLY, DomainException::class],
    ]);
})->with([
    'through a worker' => [function (): void {
        Queue::push(new Nested);
        emptyQueue();
    }],
    'at once' => [fn () => dispatch_sync(new Nested)],
]);

it('keeps the errors of the tasks out of the request that runs the scheduler', function () {
    app()->instance(Schedule::class, $schedule = new Schedule);
    $schedule->call(fn () => throw new DomainException('Refused'))->name('refused');
    $schedule->call(fn () => false)->name('failed');
    Route::get('/cron', function () {
        // A process may run it several times.
        event(new CommandStarting('schedule:run', new ArrayInput([]), new NullOutput));
        event(new CommandStarting('schedule:run', new ArrayInput([]), new NullOutput));
        Artisan::call('schedule:run');

        return 'ok';
    });

    $this->visit('/cron')->assertOk();

    expect($this->frames()->entries()->rows('label', 'status', 'exception_class'))->toBe([
        ['refused', 500, DomainException::class],
        ['failed', 500, ''],
        ['GET /cron', 200, ''],
    ]);
});

it('gives to its job or task the line of an error, which Laravel writes once it is over', function (Closure $run) {
    config(['veille.logs' => true]);
    $run();
    Log::info('Nothing to do');
    app(EntryTracker::class)->processEnded();

    $frames = $this->frames();
    $owners = array_map(static fn (Frame $entry): string => $entry->id('entry_id'), $frames->entries()->all());
    $lines = array_map(static fn (Frame $line): string => $line->id('entry_id'), $frames->details(EntryKind::Line)->all());
    // One for each attempt. What the worker does next belongs to nobody.
    $last = array_pop($lines);
    expect($owners)->not->toBeEmpty()->toBe($lines)->not->toContain($last);
})->with([
    'job' => [function (): void {
        Queue::push(new FailsAlways);
        emptyQueue();
    }],
    'task' => [function (): void {
        app()->instance(Schedule::class, $schedule = new Schedule);
        $schedule->call(fn () => throw new LogicException('No stock'))->name('import');
        event(new CommandStarting('schedule:run', new ArrayInput([]), new NullOutput));
        Artisan::call('schedule:run');
    }],
]);

it('sends a command whose worker stops in what follows a job', function () {
    Queue::push(static fn () => defer(static fn () => app(EntryTracker::class)->processEnded()));

    event(new CommandStarting('app:drain', new ArrayInput([]), new NullOutput));
    emptyQueue();

    expect($this->frames()->entries()->rows('label', 'status'))->toBe([[CallQueuedClosure::class, 200], ['artisan app:drain', 500]]);
});

it('sends the timeout of a job in what it deferred', function () {
    // Laravel then kills the worker.
    Event::listen(JobProcessed::class, fn (JobProcessed $event) => defer(fn () => event(new JobTimedOut('database', $event->job))));
    Queue::push(new Nested);

    emptyQueue();

    expect($this->frames()->entries()->rows('label', 'status', 'exception_class'))->toBe([
        [Nested::class, 200, ''],
        [Nested::class, Entry::ERROR_ONLY, TimeoutExceededException::class],
    ]);
});

it('gives to its job the error of a listener that fails after it', function () {
    Event::listen(JobProcessed::class, fn () => throw new DomainException('Refused'));
    Queue::push(new Nested);

    emptyQueue();

    expect($this->frames()->entries()->rows('label', 'status', 'exception_class'))->toBe([
        [Nested::class, 200, ''],
        [Nested::class, Entry::ERROR_ONLY, DomainException::class],
    ]);
});

it('keeps the error that two jobs share in each of them', function () {
    $error = new DomainException('Refused');
    Event::listen(JobProcessing::class, fn () => throw $error);
    Collection::times(2, fn () => Queue::push(new Nested));

    emptyQueue();

    expect($this->frames()->entries()->rows('label', 'status', 'exception_class'))
        ->toBe(array_fill(0, 2, [Nested::class, 500, DomainException::class]));
});

it('counts as failed a job that declares its failure', function () {
    Queue::push(new DeclaresFailure);

    emptyQueue();

    expect($this->frames()->entries()->rows('label', 'status', 'exception_class'))->toBe([[DeclaresFailure::class, 500, LogicException::class]]);
});

it('does not take for an entry a command that a worker calls between two jobs', function () {
    event(new CommandStarting('queue:work', new ArrayInput([]), new NullOutput));
    event(new CommandStarting('cache:warm', new ArrayInput([]), new NullOutput));
    app(EntryTracker::class)->processEnded();

    expect($this->frames()->entries())->toBeEmpty();
});

it('sends a deployment command that fails without an error', function () {
    event(new CommandStarting('migrate', $input = new ArrayInput([]), $output = new NullOutput));
    event(new CommandFinished('migrate', $input, $output, 1));
    app(EntryTracker::class)->processEnded();

    expect($this->frames()->entries()->rows('label', 'status'))->toBe([['artisan migrate', 500]]);
});

it('leaves out the commands that would teach nothing', function (string $command) {
    event(new CommandStarting($command, $input = new ArrayInput([]), $output = new NullOutput));
    event(new CommandFinished($command, $input, $output, 0));
    app(EntryTracker::class)->processEnded();

    expect($this->frames()->entries())->toBeEmpty();
})->with(['horizon:supervisor', 'mcp:start', 'octane:start', 'optimize:clear', 'tinker', 'veille']);

it('counts one failure for a job whose model is gone', function () {
    Queue::push(new WelcomesUser(new User()->forceFill(['id' => 1])));

    emptyQueue();

    expect($this->frames()->entries()->rows('label', 'status', 'exception_class'))->toBe([
        [WelcomesUser::class, 500, ModelNotFoundException::class],
    ]);
});

it('counts the wait of a failed job from the moment it is sent again', function () {
    config(['queue.failed' => ['driver' => 'file', 'path' => "$this->directory/failed.json"]]);
    Queue::push(new FailsAlways);
    emptyQueue();
    usleep(500_000);
    Artisan::call('queue:retry', ['id' => ['all']]);

    emptyQueue();

    $attempts = $this->frames()->entries(EntryKind::Job)->rows('attempt', 'waited_us');
    expect(array_column($attempts, 0))->toBe([1, 2, 1, 2]);
    expect($attempts[2][1])->toBeBetween(1, 499_999);
});

it('does not guess the wait of a job that Horizon sends again', function () {
    Queue::push(new Nested);
    // What its dashboard adds. The date is that of the first dispatch.
    DB::table('jobs')->update(['payload->retry_of' => 'a']);

    emptyQueue();

    expect($this->frames()->entries()->rows('attempt', 'waited_us'))->toBe([[1, 0]]);
});

it('names the command that waited in a queue, without its arguments', function () {
    Artisan::queue('about', ['--only' => 'canary']);
    Artisan::queue('about --only=canary');

    emptyQueue();

    expect($this->frames()->entries()->rows('label'))->toBe([['artisan about'], ['artisan about']]);
});

it('does not give to another task the line of an error that comes once a task is started in the background', function () {
    config(['veille.logs' => true]);
    app()->instance(Schedule::class, $schedule = new Schedule);
    $schedule->call(static fn () => null)->name('import');
    $schedule->exec('true')->runInBackground();
    event(new CommandStarting('schedule:run', new ArrayInput([]), new NullOutput));
    // After Veille, which listens from the start of the command.
    Event::listen(ScheduledTaskFinished::class, static fn (ScheduledTaskFinished $event) => $event->task->runInBackground ? throw new LogicException('No stock') : null);
    Artisan::call('schedule:run');
    app(EntryTracker::class)->processEnded();

    $frames = $this->frames();
    expect($frames->details(EntryKind::Line)->sole()->id('entry_id'))->not->toBe($frames->entries()[0]->id('entry_id'));
});

it('holds no longer a finished entry once another one begins', function () {
    $tracker = app(EntryTracker::class);
    $finished = WeakReference::create($tracker->begin(EntryKind::Request, 'GET /orders'));
    $tracker->finish(200);

    $tracker->begin(EntryKind::Request, 'GET /orders');

    expect($finished->get())->toBeNull();
});
