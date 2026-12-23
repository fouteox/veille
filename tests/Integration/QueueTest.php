<?php

declare(strict_types=1);

use Illuminate\Auth\GenericUser;
use Illuminate\Queue\MaxAttemptsExceededException;
use Illuminate\Queue\TimeoutExceededException;
use Illuminate\Support\Str;
use Symfony\Component\ErrorHandler\Error\FatalError;
use Symfony\Component\Process\ExecutableFinder;
use Symfony\Component\Process\Process;
use Veille\Entries\EntryKind;
use Veille\Entries\Flag;
use Veille\Tests\Support\Application;
use Veille\Tests\Support\Frame;
use Veille\Tests\Support\Frames;
use Veille\Tests\Support\Port;

// Real workers on Redis, then Horizon: what Veille receives is what happened.

/**
 * What each dispatch leads to, in the order of the starts: the job, its exception ('' when the process ends
 * without one, null for a success) and its number of queries.
 *
 * @return array<string, list<array{string, ?string, int}>>
 */
function expectedRuns(): array
{
    return [
        'Succeeds' => [['Succeeds', null, 2]],
        'Later' => [['Silent', null, 0]],
        'FailsOnce' => [['FailsOnce', 'RuntimeException', 1], ['FailsOnce', null, 1]],
        'FailsAlways' => [['FailsAlways', 'RuntimeException', 1], ['FailsAlways', 'RuntimeException', 1]],
        'DeclaresFailure' => [['DeclaresFailure', 'LogicException', 0]],
        'Releases' => [['Releases', null, 0], ['Releases', null, 0]],
        'TimesOut' => [['TimesOut', TimeoutExceededException::class, 2]],
        'TimesOutOnce' => [['TimesOutOnce', TimeoutExceededException::class, 1], ['TimesOutOnce', null, 1]],
        'TimesOutNested' => [['TimesOutNested', TimeoutExceededException::class, 1], ['Sleeps', TimeoutExceededException::class, 3]],
        // A killed attempt cannot send anything. Only the next one is known.
        'KilledOnce' => [['KilledOnce', null, 1]],
        'Killed' => [['Killed', MaxAttemptsExceededException::class, 0]],
        'ExhaustsMemory' => [['ExhaustsMemory', FatalError::class, 2], ['ExhaustsMemory', MaxAttemptsExceededException::class, 0]],
        'Exits' => [['Exits', '', 1], ['Exits', MaxAttemptsExceededException::class, 0]],
        'Forks' => [['Forks', null, 1], ['Nested', null, 1]],
        'DispatchesOthers' => [['DispatchesOthers', null, 2], ['Nested', null, 1], ['Succeeds', null, 2]],
        // Laravel runs what a job defers once the job is over.
        'Defers' => [['Defers', null, 0], ['Defers', 'DomainException', 1]],
        'Renamed' => [['Renamed', null, 0]],
        'Closure' => [['CallQueuedClosure', null, 0]],
        'SendReceipt' => [['SendReceipt', null, 0]],
        'InvoiceReady' => [['InvoiceReady', null, 0]],
    ];
}

/**
 * The jobs of each request, in the order of the requests.
 *
 * @return list<Frames>
 */
function jobsByRequest(Frames $frames): array
{
    $sorted = $frames->entries()->sortBy(static fn (Frame $entry): int => $entry->int('start_us'));
    $jobs = $sorted->entries(EntryKind::Job);
    $byRequest = [];
    foreach ($sorted->entries(EntryKind::Request) as $request) {
        $byRequest[] = $jobs->filter(static fn (Frame $job): bool => $job->id('trace_id') === $request->id('trace_id'))->values();
    }

    return $byRequest;
}

/** @return array{string, ?string, int} */
function describeRun(Frame $job, Frames $frames): array
{
    $labels = $frames->labels();
    // Laravel also records the failure in its table during the attempt.
    $queries = $frames->of($job)->filter(static fn (Frame $query): bool => ! str_contains($labels[$query->id('key')], 'failed_jobs'));
    $failed = $job->int('status') >= 500 || $job->has(Flag::EXCEPTION);

    return [class_basename($job->text('label')), $failed ? $job->text('exception_class') : null, $queries->count()];
}

beforeEach(function () {
    $port = (string) Port::free();
    $this->application = new Application([
        'QUEUE_CONNECTION' => 'redis',
        'REDIS_CLIENT' => 'predis',
        'REDIS_PORT' => $port,
        'REDIS_QUEUE_RETRY_AFTER' => '3',
    ]);
    $this->application->processes->start(new Process(['redis-server', '--port', $port, '--bind', '127.0.0.1', '--save', '', '--appendonly', 'no']));
    $this->url = $this->application->serve();
});

afterEach(fn () => $this->application->stop());

it('sends each attempt of each job, in the trace of its request', function (string ...$worker) {
    $this->application->processes->start($this->application->artisan(...$worker));
    $expected = expectedRuns();
    foreach (array_keys($expected) as $job) {
        expect($this->application->get("$this->url/dispatch/$job"))->toBe('ok');
    }
    $total = count(array_merge(...array_values($expected)));
    $this->application->received(fn (Frames $frames): bool => $frames->entries(EntryKind::Job)->count() >= $total, 60);
    $frames = $this->application->settle(milliseconds: 1000);

    // No entry comes twice, and no job is out of the trace of a request.
    $entries = $frames->entries();
    $byRequest = array_combine(array_keys($expected), jobsByRequest($frames));
    expect($entries->unique(fn (Frame $entry): string => $entry->id('entry_id')))->toHaveCount($entries->count())
        ->and(array_map(fn (Frames $jobs): array => $jobs->toBase()->map(fn (Frame $job): array => describeRun($job, $frames))->all(), $byRequest))->toBe($expected)
        ->and($frames->entries(EntryKind::Job)->count())->toBe($total)
        ->and($this->application->veille->bytes())->not->toContain(CANARY);

    $attempts = [
        ...array_fill_keys(['FailsOnce', 'FailsAlways', 'Releases', 'TimesOutOnce', 'ExhaustsMemory', 'Exits'], [[1, true], [2, false]]),
        ...array_fill_keys(['KilledOnce', 'Killed'], [[2, false]]),
    ];
    $user = workbenchUser();
    foreach ($byRequest as $name => $jobs) {
        $page = $entries->firstOrFail(fn (Frame $entry): bool => $entry->id('trace_id') === $jobs->firstOrFail()->id('trace_id') && $entry->isEntry(EntryKind::Request));
        $signedIn = $name === 'Later' ? $user : '0';
        expect($page->id('user'))->toBe($signedIn);
        foreach ($jobs as $job) {
            expect([$job->id('user'), ...$job->get('server', 'release')])->toBe([$signedIn, 'test-1', 'v7']);
        }
        // A job that runs at once has neither a queue nor a wait.
        $isInline = fn (Frame $job): bool => in_array(class_basename($job->text('label')), ['Nested', 'Sleeps'], true);
        $inline = $jobs->filter($isInline);
        $queued = $jobs->reject($isInline);
        foreach ($inline as $job) {
            expect($job->get('queue', 'waited_us', 'attempt'))->toBe(['', 0, 1])
                ->and($job->has(Flag::REQUEUED))->toBeFalse();
        }
        $seen = $queued->toBase()->map(fn (Frame $job): array => [$job->int('attempt'), $job->has(Flag::REQUEUED)])->values()->all();
        expect($seen)->toBe($attempts[$name] ?? array_fill(0, count($seen), [1, false]), $name);
        foreach ($queued as $job) {
            expect($job->text('queue'))->toBe($name === 'Later' ? 'client-?' : 'default');
            // After the first attempt, or when a transaction held the job, nothing says since when it waits.
            $isKnown = $job->int('attempt') === 1 && $name !== 'Closure' && ! $job->has(Flag::COUNTED);
            expect($job->int('waited_us') > 0)->toBe($isKnown, $name);
        }
    }
    // The two seconds that the application asked for are not a wait.
    $later = $byRequest['Later']->firstOrFail();
    $request = $entries->firstOrFail(fn (Frame $entry): bool => $entry->id('trace_id') === $later->id('trace_id'));
    expect($later->int('start_us') - $later->int('waited_us') - $request->int('start_us'))->toBeBetween(1_900_000, 2_500_000);
})->with('workers')->skip(fn (): bool => new ExecutableFinder()->find('redis-server') === null, 'redis-server is not installed');

it('never mixes the jobs of a worker', function (string ...$worker) {
    $this->application->processes->start($this->application->artisan(...$worker));
    $expected = [
        'ReadsNames' => [['ReadsNames', null, 3]],
        'ReportsError' => [['ReportsError', 'LogicException', 1]],
        'Silent' => [['Silent', null, 0]],
    ];
    $jobs = array_merge(...array_fill(0, 40, array_keys($expected)));
    foreach ($jobs as $job) {
        $this->application->get("$this->url/dispatch/$job");
    }
    $this->application->received(fn (Frames $frames): bool => $frames->entries(EntryKind::Job)->count() >= count($jobs), 60);
    $frames = $this->application->settle();

    foreach (jobsByRequest($frames) as $index => $found) {
        expect($found->toBase()->map(fn (Frame $job): array => describeRun($job, $frames))->all())->toBe($expected[$jobs[$index]]);
    }
    // The text of each query is that of its own job.
    $labels = $frames->labels();
    $queries = [];
    foreach ($frames->entries(EntryKind::Job) as $job) {
        foreach ($frames->of($job) as $query) {
            $queries[] = class_basename($job->text('label')).': '.$labels[$query->id('key')];
        }
    }
    expect(array_count_values($queries))->toEqualCanonicalizing([
        'ReadsNames: select name from users where id = ?' => 120,
        'ReportsError: select email from users where id = ?' => 40,
    ]);
})->with('workers')->skip(fn (): bool => new ExecutableFinder()->find('redis-server') === null, 'redis-server is not installed');

dataset('workers', [
    'queue:work' => ['queue:work', 'redis', '--queue=default,client-1234567', '--sleep=0.1', '--tries=1', '--timeout=20'],
    'Horizon' => ['horizon'],
]);

/** What Veille knows of the user that workbench/routes/web.php signs in. */
function workbenchUser(): string
{
    $key = Str::match('/APP_KEY=(\S+)/', (string) file_get_contents(__DIR__.'/../../testbench.yaml'));
    $fingerprint = unpack('J', hash_hmac('sha256', GenericUser::class.':4242', $key, binary: true))[1] ?? null;

    return is_int($fingerprint) ? sprintf('%u', $fingerprint) : '';
}
