<?php

declare(strict_types=1);

use Illuminate\Bus\BatchFactory;
use Illuminate\Bus\DatabaseBatchRepository;
use Illuminate\Cache\DatabaseStore;
use Illuminate\Database\Events\QueryExecuted;
use Illuminate\Database\QueryException;
use Illuminate\Database\SQLiteConnection;
use Illuminate\Events\Dispatcher;
use Veille\Entries\EncodedEntry;
use Veille\Entries\Entry;
use Veille\Entries\EntryKind;
use Veille\Entries\Flag;
use Veille\Entries\Origin;
use Veille\Entries\TraceContext;
use Veille\Tests\Support\Clock;
use Veille\Tests\Support\Frame;
use Veille\Tests\Support\Frames;
use Veille\Tests\Support\Protocol;

function entry(EntryKind $kind = EntryKind::Request, string $label = 'GET /a', bool $kept = true, ?float $startedAt = null, Origin $origin = new Origin): Entry
{
    return new Entry($kind, $label, new TraceContext(7, $kept ? 100 : 0, $kept), $origin, $startedAt);
}

function here(): Origin
{
    return new Origin(root: dirname(__DIR__));
}

function uint64(string $hexadecimal): string
{
    $value = unpack('J', (string) hex2bin($hexadecimal))[1] ?? null;

    return is_int($value) ? sprintf('%u', $value) : throw new UnexpectedValueException($hexadecimal);
}

test('an entry that is not kept still sends its summary', function (EntryKind $kind) {
    $entry = entry($kind, kept: false);
    $entry->query(10, 'select 1');
    $entry->query(20, 'select 1');
    $encoded = $entry->finish(200, 100);
    $frames = Frame::all($encoded->bytes);
    expect($frames)->toHaveCount(1);
    expect($encoded->events)->toBe(1);
    expect($frames[0]->get('kind', 'sample_percent', 'flags'))->toBe([$kind->value, 0, 0]);
    expect($frames[0]->get('query_count', 'query_us', 'repeat_max'))->toBe([2, 30, 2]);
    expect($entry->context())->toEqual(new TraceContext(7, 0, false));
})->with([EntryKind::Request, EntryKind::Job]);

test('errors, exceptions and slow entries are always kept', function (EntryKind $kind, int $status, int $durationUs, bool $exception) {
    $entry = entry($kind, kept: false);
    $entry->query(10, 'select 1');
    if ($exception) {
        $entry->report(new LogicException);
    }
    $encoded = $entry->finish($status, $durationUs);
    expect(Frame::all($encoded->bytes))->toHaveCount(2);
    expect($encoded->events)->toBe(2);
    expect($entry->context())->toEqual(new TraceContext(7, 100, true));
})->with([EntryKind::Request, EntryKind::Job])->with([
    'error' => [500, 100, false],
    'exception' => [200, 100, true],
    'slow' => [200, 1_000_001, false],
]);

test('the special statuses are those of the protocol', function () {
    expect(['error_only' => Entry::ERROR_ONLY, 'no_answer' => Entry::NO_RESPONSE])->toBe(Protocol::read()->statuses);
});

test('the levels are those of the protocol', function () {
    expect(Entry::LEVELS)->toBe(Protocol::read()->levels);
});

// The server judges a slow request and an N+1 the same way: crates/veille-server/src/storage/tests/issues.rs.
test('the thresholds are those of the protocol', function () {
    ['slow_us' => $slow, 'repeats' => $repeats, 'failed_status' => $failed] = Protocol::read()->thresholds;
    $flags = static fn (int $status, int $durationUs): int => Frame::first(entry(kept: false)->finish($status, $durationUs)->bytes)->int('flags');
    expect([$flags(200, $slow), $flags(200, $slow + 1)])->toBe([0, Flag::KEPT]);
    expect([$flags($failed - 1, 100), $flags($failed, 100)])->toBe([0, Flag::KEPT]);
    $location = static function (int $times): string {
        $entry = entry(origin: here());
        for ($i = 0; $i < $times; $i++) {
            $entry->query(10, 'select 1');
        }

        return Frame::first($entry->finish(200, 100)->bytes)->text('repeat_location');
    };
    expect($location($repeats - 1))->toBe('');
    expect($location($repeats))->toStartWith('Unit/EntryTest.php:');
});

test('the most repeated query does not depend on sampling', function (bool $kept) {
    $entry = entry(kept: $kept);
    foreach (['select a from t' => 1, 'select b from t' => 3, 'select c from t' => 2] as $sql => $times) {
        for ($i = 0; $i < $times; $i++) {
            $entry->query(10, $sql, 'pgsql');
        }
    }
    $frame = Frame::first($entry->finish(200, 100)->bytes);
    expect($frame->int('repeat_max'))->toBe(3);
    expect($frame->id('repeat_key'))->toBe(uint64(hash('xxh3', 'select b from t')));
    expect($frame->has(Flag::MISSING_DETAILS))->toBeFalse();
})->with([true, false]);

test('queries that differ only by their values are the same query', function () {
    $entry = entry();
    for ($i = 0; $i < 4; $i++) {
        $entry->query(10, "select a from t where id = $i");
    }
    $entry->query(10, 'select b from t');
    expect(Frame::first($entry->finish(200, 100)->bytes)->int('repeat_max'))->toBe(4);
});

test('the same text is read in the dialect of each database', function () {
    $entry = entry();
    foreach (['pgsql', 'mysql'] as $driver) {
        $entry->query(10, 'select "a" from t', $driver);
    }
    [, $postgres, $mysql] = Frame::all($entry->finish(200, 100)->bytes);
    expect([$postgres->text('label'), $mysql->text('label')])->toBe(['select "a" from t', 'select ? from t']);
});

test('the line that repeats a query is known, whatever its other values', function () {
    $entry = entry(origin: here());
    $entry->query(10, 'select a from t where id = 0');
    $line = __LINE__ + 2;
    for ($i = 0; $i < 5; $i++) {
        $entry->query(10, 'select a from t where id = 1');
    }
    $entry->query(10, 'select a from t where id = 2');
    expect(Frame::first($entry->finish(200, 100)->bytes)->get('repeat_max', 'repeat_location'))->toBe([7, "Unit/EntryTest.php:$line"]);
});

test('a repeated query says which line runs it', function (bool $kept) {
    $entry = entry(kept: $kept, origin: here());
    $line = __LINE__ + 2;
    for ($i = 0; $i < 6; $i++) {
        $entry->query(10, 'select a from t');
    }
    for ($i = 0; $i < 5; $i++) {
        $entry->query(10, 'select b from t');
    }
    expect(Frame::first($entry->finish(200, 100)->bytes)->get('repeat_location'))->toBe(["Unit/EntryTest.php:$line"]);
})->with([true, false]);

test('a query repeated deep inside dependencies also says which line runs it', function () {
    $root = dirname(__DIR__).'/Fixtures/application';
    require_once "$root/vendor/engine/view.php";
    require_once "$root/page.php";
    $entry = entry(origin: new Origin(root: $root));
    for ($i = 0; $i < 5; $i++) {
        farPage(static fn () => $entry->query(10, 'select a from t'));
    }
    expect(Frame::first($entry->finish(200, 100)->bytes)->get('repeat_location'))->toBe(['page.php:13']);
});

// The error is known only once it has come up: the current stack would show who reports it.
test('a repeated query that fails also says which line runs it', function () {
    $entry = entry(origin: here());
    $fail = static fn (): Throwable => new QueryException('sqlite', 'select a from t', [], new RuntimeException);
    $line = __LINE__ + 2;
    for ($i = 0; $i < 5; $i++) {
        $error = $fail();
        $entry->report($error);
    }
    expect(Frame::first($entry->finish(200, 100)->bytes)->get('repeat_location'))->toBe(["Unit/EntryTest.php:$line"]);
});

test('a failed query without a line of the application does not take that of its report', function () {
    $entry = entry(origin: here());
    for ($i = 0; $i < 5; $i++) {
        $entry->query(0, 'select a from t', error: errorAt('/elsewhere/a.php', 1));
    }
    expect(Frame::first($entry->finish(200, 100)->bytes)->get('repeat_max', 'repeat_location'))->toBe([5, '']);
});

// A rate limiter reads the cache eight times, and its default store is the database. The jobs of a batch read it again.
test('a query that Laravel repeats for itself is left out', function (Closure $read, string $root, int $repeats) {
    $entry = entry(origin: new Origin(root: $root));
    $events = new Dispatcher;
    $events->listen(QueryExecuted::class, static fn (QueryExecuted $query) => $entry->query(10, $query->sql));
    $database = new SQLiteConnection(new PDO('sqlite::memory:'));
    $database->statement('create table cache (key, value, expiration)');
    $database->statement('create table job_batches (id)');
    $database->setEventDispatcher($events);
    for ($i = 0; $i < 8; $i++) {
        $read($database);
    }
    $entry->query(10, 'select a from t');
    expect(Frame::first($entry->finish(200, 100)->bytes)->get('query_count', 'repeat_max'))->toBe([9, $repeats]);
})->with([
    'cache' => [static fn (SQLiteConnection $database): mixed => new DatabaseStore($database, 'cache')->get('attempts')],
    'batch' => [static fn (SQLiteConnection $database): mixed => new DatabaseBatchRepository(new ReflectionClass(BatchFactory::class)->newInstanceWithoutConstructor(), $database, 'job_batches')->find('a')],
])->with(['without a line of the application' => ['/elsewhere', 1], 'called in a loop' => [dirname(__DIR__), 8]]);

test('only the first repeated queries look for a line', function (int $others, bool $found) {
    $entry = entry(origin: here());
    for ($i = 0; $i < 5 * $others; $i++) {
        $entry->query(10, 'select a from t'.($i % $others));
    }
    for ($i = 0; $i < 6; $i++) {
        $entry->query(10, 'select b from t');
    }
    expect(Frame::first($entry->finish(200, 100)->bytes)->text('repeat_location') !== '')->toBe($found);
})->with([[15, true], [16, false]]);

test('a logged error keeps the trace and says where it comes from', function () {
    $entry = entry(kept: false, origin: here());
    $entry->logError('error', 'Refused for mary@example.com');
    $line = __LINE__ - 1;
    $entry->logError('critical', 'Another one');
    expect([$entry->hasFailed(), $entry->hasException()])->toBe([true, false]);
    $frame = Frame::first($entry->finish(200, 100)->bytes);
    expect($frame->get('flags', 'exception_class', 'message'))->toBe([Flag::KEPT | Flag::EXCEPTION, 'Log::error', 'Refused for [email]']);
    expect(explode("\n", $frame->text('stack'))[0])->toBe("Unit/EntryTest.php:$line");
});

test('a logged error says that it was cut, even if the mask makes it short', function () {
    $entry = entry();
    $entry->logError('error', 'Refused "'.str_repeat('a ', 4500).'"');
    $frame = Frame::first($entry->finish(200, 100)->bytes);
    expect($frame->text('message'))->toBe('Refused ?');
    expect($frame->has(Flag::CUT_TEXT))->toBeTrue();
});

test('an exception replaces a logged error, never the other way round', function (bool $exceptionFirst) {
    $entry = entry();
    $exceptionFirst ? $entry->report(new LogicException('Refused')) : $entry->logError('error', 'Refused');
    $exceptionFirst ? $entry->logError('error', 'Refused') : $entry->report(new LogicException('Refused'));
    expect(Frame::first($entry->finish(200, 100)->bytes)->get('exception_class'))->toBe(['LogicException']);
})->with([true, false]);

/** @return list<list<mixed>> level and text of the lines of the log sent with an entry */
function sentLines(EncodedEntry $encoded): array
{
    return new Frames(Frame::all($encoded->bytes))->details(EntryKind::Log)->rows('status', 'label');
}

test('an error comes with the last lines of the log, masked, and nothing else does', function (int $status, bool $sent) {
    $entry = entry(kept: false);
    $entry->query(10, 'select 1');
    for ($i = 1; $i <= 21; $i++) {
        Clock::advance(1000);
        $entry->log('debug', "Line $i");
    }
    $entry->log('warning', "Stock is low for mary@example.com,\none left");
    $encoded = $entry->finish($status, 100);
    $frames = new Frames(Frame::all($encoded->bytes));
    $lines = $frames->details(EntryKind::Log);
    expect($encoded->events)->toBe(count($frames));
    // The queries are all there: the lines are not counted among them.
    expect($frames[0]->has(Flag::MISSING_DETAILS))->toBeFalse();
    if (! $sent) {
        expect($lines)->toBeEmpty();

        return;
    }
    expect($lines)->toHaveCount(Protocol::read()->trace['max_log_lines']);
    expect($lines->first()?->get('status', 'label', 'start_us', 'duration_us'))->toBe([100, 'Line 3', Clock::START + 3000, 0]);
    expect($lines->last()?->get('status', 'label'))->toBe([300, 'Stock is low for [email], one left']);
})->with(['failure' => [500, true], 'success' => [200, false], 'refusal' => [404, false]]);

test('each error has the lines that precede it', function () {
    $entry = entry();
    $entry->log('info', 'First');
    $entry->report(errorAt('/app/a.php', 1, 'a'));
    $entry->log('error', 'a');
    $entry->report(errorAt('/app/b.php', 1, 'b'));
    $entry->log('error', 'b');
    expect(sentLines($entry->finish(200, 100)))->toBe([[200, 'First'], [400, 'a']]);
    expect(sentLines($entry->earlierErrors()[0]))->toBe([[200, 'First']]);
    // What runs after the response goes on from there.
    $next = $entry->followUp();
    $next->report(errorAt('/app/c.php', 1, 'c'));
    expect(sentLines($next->finish(Entry::ERROR_ONLY)))->toBe([[200, 'First'], [400, 'a'], [400, 'b']]);
});

test('the lines of an error that comes again precede its last time', function () {
    $entry = entry();
    $entry->log('info', 'First');
    $entry->report(errorAt('/app/a.php', 1, 'a'));
    $entry->log('info', 'Second');
    $last = errorAt('/app/a.php', 1, 'a');
    $entry->report($last);
    // Laravel announces an exception several times, which does not make it another one.
    $entry->log('error', 'a');
    $entry->report($last);
    expect(sentLines($entry->finish(200, 100)))->toBe([[200, 'First'], [200, 'Second']]);
});

test('a line that comes again only sends its text once, apart from the same text of a query', function () {
    $entry = entry();
    foreach (['info', 'notice'] as $level) {
        $entry->log($level, 'select name from users');
    }
    $entry->query(10, 'select name from users');
    $entry->report(new LogicException);
    [$first, $second, $query] = array_slice(Frame::all($entry->finish(500, 100)->bytes), 1);
    expect([$first->text('label'), $second->text('label'), $query->text('label')])->toBe(['select name from users', '', 'select name from users']);
    expect($second->id('key'))->toBe($first->id('key'));
});

test('the lines stay whatever the queries weigh, and say when they are cut', function () {
    $entry = entry(origin: here());
    for ($i = 0; $i < 20; $i++) {
        $entry->log('info', "$i ".str_repeat('word ', 2000));
        $entry->query(10, "select c$i, ".str_repeat('a', 13_000));
    }
    $encoded = $entry->finish(500, 100);
    $lines = new Frames(Frame::all($encoded->bytes))->details(EntryKind::Log);
    expect(strlen($encoded->bytes))->toBeLessThanOrEqual(Protocol::read()->trace['max_bytes']);
    expect($lines)->toHaveCount(20);
    expect($lines[0]->has(Flag::CUT_TEXT))->toBeTrue();
    expect(strlen($lines[0]->text('label')))->toBeLessThanOrEqual(Protocol::read()->maxBytes['message']);
});

test('a line keeps its level, loses its values and the folder of the application, and says that it was cut', function () {
    $entry = entry(origin: here());
    $entry->log('warning', 'Read '.dirname(__DIR__).'/data/a.json');
    $entry->log('verbose', 'Not a level of Laravel');
    $entry->log('info', 'Refused "'.str_repeat('a ', 4500).'"');
    $encoded = $entry->finish(500, 100);
    expect(sentLines($encoded))->toBe([[300, 'Read data/a.json'], [200, 'Not a level of Laravel'], [200, 'Refused ?']]);
    expect(Frame::all($encoded->bytes)[3]->has(Flag::CUT_TEXT))->toBeTrue();
});

test('the end of a long line does not stay in memory', function () {
    $entry = entry();
    $before = memory_get_usage();
    for ($i = 0; $i < 20; $i++) {
        $entry->log('info', str_repeat((string) $i, 1_000_000));
    }
    expect(memory_get_usage() - $before)->toBeLessThan(1_000_000);
});

/** @return list<string> class and message of each error of a finished entry, its own first */
function sentErrors(Entry $entry): array
{
    $sent = [$entry->finish(500), ...$entry->earlierErrors()];

    return array_map(static function (EncodedEntry $encoded): string {
        $frame = Frame::first($encoded->bytes);

        return trim($frame->text('exception_class').' '.$frame->text('message'));
    }, $sent);
}

// Losing an error in silence is the worst that a monitoring tool can do.
test('each reported exception is sent, the last one with the entry', function (Closure $report, array $expected) {
    $entry = entry(kept: false);
    $report($entry);
    expect(sentErrors($entry))->toBe($expected);
})->with(function (): array {
    [$a, $b] = [new LogicException('a'), new RuntimeException('b')];
    $wrapper = new DomainException('w', 0, new RuntimeException('between', 0, $a));
    $report = static fn (Throwable ...$errors): Closure => static fn (Entry $entry) => array_walk($errors, static fn (Throwable $error) => $entry->report($error));
    $fail = static fn (string $place): Throwable => errorAt("/app/$place.php", 1, $place);
    $refuse = static fn (int $order): Throwable => errorAt('/app/Orders.php', 1, "Order $order refused");

    return [
        'none' => [$report(), ['']],
        'one' => [$report($a), ['LogicException a']],
        'two' => [$report($a, $b), ['RuntimeException b', 'LogicException a']],
        'the same one again' => [$report($a, $b, $a), ['LogicException a', 'RuntimeException b']],
        'thrown again inside another one' => [$report($a, $b, $wrapper), ['DomainException w', 'RuntimeException b']],
        // With $exceptions->map(), Laravel reports the new exception, then answers with the first one.
        'then the cause of another one' => [$report($wrapper, $a), ['DomainException w']],
        'before and after another one' => [$report($a, $wrapper, $a), ['DomainException w']],
        'two others with the same cause' => [$report($wrapper, new ErrorException('v', previous: $a)), ['ErrorException v', 'DomainException w']],
        'the same failure again' => [$report(...array_map($fail, ['a', 'b', 'a'])), ['LogicException a', 'LogicException b']],
        // The server gathers them in one issue: this execution must count once.
        'the same failure in a loop' => [$report($b, ...array_map($refuse, range(1, 30))), ['LogicException Order 30 refused', 'RuntimeException b']],
        'too many' => [
            $report(...array_map($fail, range('a', 'z'))),
            ['LogicException z', ...array_map(static fn (string $message): string => "LogicException $message", range('a', 'j'))],
        ],
    ];
});

test('an earlier error belongs to its entry, which already counts the execution', function () {
    $job = entry(EntryKind::Job, 'App\\Jobs\\Send', kept: false);
    $job->fromQueue('high', 2);
    $job->user = 7;
    $job->query(10, 'select 1');
    Clock::advance(5000);
    $job->report(new LogicException('a'));
    Clock::advance(3_600_000_000);
    $job->report(new LogicException('b'));
    $main = Frame::first($job->finish(500)->bytes);
    [$earlier] = $job->earlierErrors();
    expect($earlier->events)->toBe(1);
    $frame = Frame::first($earlier->bytes);
    expect($frame->get('trace_id', 'key', 'queue', 'attempt', 'user'))->toBe($main->get('trace_id', 'key', 'queue', 'attempt', 'user'));
    expect($frame->id('entry_id'))->not->toBe($main->id('entry_id'));
    // In a long import, the first error may be hours old.
    expect($frame->get('start_us', 'duration_us'))->toBe([Clock::START + 5000, 0]);
    expect($frame->get('status', 'flags', 'query_count'))->toBe([Entry::ERROR_ONLY, Flag::KEPT | Flag::EXCEPTION | Flag::COUNTED, 0]);
});

// Each query starts before the moment it is announced.
test('an entry starts before Veille', function () {
    $entry = entry(startedAt: Clock::seconds(-40_000));
    Clock::advance(5000);
    $entry->query(2000, 'select id from users');
    Clock::advance(1000);
    $entry->query(300, 'select id from orders');
    Clock::advance(4000);
    [$frame, $first, $second] = Frame::all($entry->finish(200)->bytes);
    expect($frame->get('start_us', 'duration_us'))->toBe([Clock::$now - 50_000, 50_000]);
    expect($first->int('start_us'))->toBe(Clock::$now - 7000);
    expect($second->int('start_us'))->toBe(Clock::$now - 4300);
    expect($first->get('trace_id', 'entry_id'))->toBe($frame->get('trace_id', 'entry_id'));
    $other = Frame::first(entry()->finish(200)->bytes);
    expect($other->id('trace_id'))->toBe($frame->id('trace_id'));
    expect($other->id('entry_id'))->not->toBe($frame->id('entry_id'));
});

test('an absurd start is ignored', function (int $offset) {
    expect(Frame::first(entry(startedAt: Clock::seconds($offset))->finish(200)->bytes)->int('duration_us'))->toBe(0);
})->with([1_000_000, -61_000_000]);

// A job often lasts more than a minute. Beyond 32 bits, the largest value says so.
test('a long job keeps its duration', function (int $elapsed, int $expected) {
    $job = entry(EntryKind::Job);
    Clock::advance($elapsed);
    expect(Frame::first($job->finish(200)->bytes)->int('duration_us'))->toBe($expected);
})->with([[180_000_000, 180_000_000], [5_000_000_000, 0xFFFFFFFF]]);

// A repetition only sends the key. The counters go beyond the limit of the details.
test('details are limited, but all are counted', function () {
    $entry = entry();
    $entry->query(1, 'select name from users where id = ?');
    for ($i = 0; $i < 1500; $i++) {
        $entry->query(10, 'select id from orders where id = ?');
    }
    $encoded = $entry->finish(200, 500);
    $frames = Frame::all($encoded->bytes);
    expect($frames)->toHaveCount(1001);
    expect($encoded->events)->toBe(1001);
    [$summary, $first, $second, $third] = $frames;
    expect($summary->get('query_count', 'query_us', 'repeat_max'))->toBe([1501, 15_001, 1500]);
    expect($summary->has(Flag::MISSING_DETAILS))->toBeTrue();
    expect($summary->id('repeat_key'))->toBe($second->id('key'));
    expect($third->id('key'))->toBe($second->id('key'));
    expect($second->id('key'))->not->toBe($first->id('key'));
    expect($first->text('label'))->toBe('select name from users where id = ?');
    expect($second->text('label'))->toBe('select id from orders where id = ?');
    expect($third->text('label'))->toBe('');
});

// Long queries, all different: a whole send stays under 128 KiB.
test('a send has a limit and says what was cut', function () {
    $entry = entry(label: str_repeat('é', 5000));
    for ($i = 0; $i < 900; $i++) {
        $entry->query(10, 'select '.str_repeat('id , ', 40).'id from users where id = ? '.str_repeat('and id = ? ', $i));
    }
    $encoded = $entry->finish(200, 500);
    $frames = Frame::all($encoded->bytes);
    expect(strlen($encoded->bytes))->toBeLessThanOrEqual(Protocol::read()->trace['max_bytes']);
    expect($frames)->toHaveCount($encoded->events);
    expect($encoded->events)->toBeLessThan(901);
    expect($frames[0]->has(Flag::MISSING_DETAILS | Flag::CUT_TEXT))->toBeTrue();
    expect($frames[0]->int('query_count'))->toBe(900);
    expect($frames[0]->text('label'))->toBe(str_repeat('é', 2048), 'no character is cut in two');
});

test('the longest texts leave their room to the entry', function () {
    $entry = entry(label: str_repeat('a', 5000), origin: here());
    for ($i = 0; $i < 20; $i++) {
        $entry->query(10, "select c$i, ".str_repeat('a', 13_000));
    }
    $entry->query(10, 'select 1');
    $deep = static function (int $depth) use (&$deep): Throwable {
        return $depth > 0 ? $deep($depth - 1) : new LogicException(str_repeat('word ', 400));
    };
    $entry->report($deep(1000));
    $encoded = $entry->finish(200, 500);
    expect(strlen($encoded->bytes))->toBeLessThanOrEqual(Protocol::read()->trace['max_bytes']);
    // The details stop at the first one that does not fit.
    expect(new Frames(Frame::all($encoded->bytes))->labels())->not->toContain('select ?');
});

test('a bulk insert larger than all the memory for SQL keeps its detail, cut', function () {
    $entry = entry();
    $entry->query(10, 'insert into t values '.str_repeat('(1),', 1 << 19).'(1)');
    [, $detail] = Frame::all($entry->finish(200, 500)->bytes);
    expect($detail->text('label'))->toBe('insert into t values (?)');
    expect($detail->has(Flag::CUT_TEXT))->toBeTrue();
});

// 200 long and different queries weigh more than 3 MiB. The memory of the application holds only one.
test('long queries do not fill the memory of the application', function () {
    $entry = entry();
    $before = memory_get_usage();
    for ($i = 0; $i < 200; $i++) {
        $entry->query(10, "select $i, ".str_repeat('a', 16_000));
    }
    expect(memory_get_usage() - $before)->toBeLessThan(1_300_000);
    expect(Frame::first($entry->finish(200)->bytes)->int('query_count'))->toBe(200);
});

test('the text of a query is cut at 12 KiB', function (int $bytes, bool $cut) {
    $entry = entry();
    $entry->query(10, 'select '.str_repeat('a', $bytes - 7));
    [, $detail] = Frame::all($entry->finish(200, 500)->bytes);
    expect(strlen($detail->text('label')))->toBe(12_288);
    expect($detail->has(Flag::CUT_TEXT))->toBe($cut);
})->with([[12_288, false], [12_289, true]]);

// A clock that runs ahead gives neither a negative wait nor an unknown one.
test('a job says where it comes from', function (?int $readyIn, int $waitedUs) {
    $job = entry(EntryKind::Job, origin: new Origin("web\n1", str_repeat('é', 200)));
    $job->fromQueue('high', 70_000, $readyIn === null ? null : Clock::seconds($readyIn));
    $job->user = 7;
    $job->requeued = true;
    expect(Frame::first($job->finish(200)->bytes)->get('flags', 'attempt', 'waited_us', 'user', 'queue', 'server', 'release'))
        ->toBe([Flag::KEPT | Flag::REQUEUED, 65_535, $waitedUs, 7, 'high', 'web 1', str_repeat('é', 127)]);
})->with([[null, 0], [-2_500_000, 2_500_000], [60_000_000, 1]]);

// Laravel times a query with the clock of the machine, which may be set back meanwhile.
test('a query never has a negative duration', function () {
    $entry = entry();
    $entry->query(-5000, 'select 1');
    [$summary, $query] = Frame::all($entry->finish(200)->bytes);
    expect($summary->int('query_us'))->toBe(0);
    expect($query->get('start_us', 'duration_us'))->toBe([Clock::$now, 0]);
});

// Outside a worker, a job is at its first attempt. A request has none.
test('only a job has attempts', function () {
    $job = entry(EntryKind::Job);
    expect(Frame::first($job->finish(200)->bytes)->int('attempt'))->toBe(1);
    $job->fromQueue('high', 0);
    expect(Frame::first($job->finish(200)->bytes)->int('attempt'))->toBe(1);
    expect(Frame::first(entry()->finish(200)->bytes)->int('attempt'))->toBe(0);
});

test('a task in the background is flagged', function () {
    $task = entry(EntryKind::Task, 'backup');
    $task->background = true;
    expect(Frame::first($task->finish(200)->bytes)->get('flags', 'attempt', 'waited_us', 'user', 'queue', 'server', 'release'))
        ->toBe([Flag::KEPT | Flag::BACKGROUND, 0, 0, 0, '', '', '']);
});

// Two failed queries, the first of which is reported twice.
test('a failed query is counted once', function () {
    $entry = entry();
    [$first, $second] = array_map(static fn (string $sql): Throwable => new QueryException('sqlite', $sql, [], new RuntimeException), ['select a', 'select b']);
    foreach ([$first, $second, $first] as $error) {
        $entry->report($error);
    }
    $frames = Frame::all($entry->finish(500)->bytes);
    expect($frames)->toHaveCount(3);
    expect($frames[0]->int('query_count'))->toBe(2);
    expect([$frames[1]->int('status'), $frames[2]->int('status')])->toBe([500, 500]);
});

test('outgoing requests are timed, among the queries', function () {
    $entry = entry();
    Clock::advance(9000);
    $entry->httpRequest(2000, 'api.test', 200);
    $entry->query(10, 'select 1');
    $entry->httpRequest(7000, 'api.test', 503);
    [$summary, $first, $query, $second] = Frame::all($entry->finish(200)->bytes);
    expect($summary->get('http_count', 'http_us', 'query_count', 'repeat_max'))->toBe([2, 9000, 1, 1]);
    expect($first->get('kind', 'duration_us', 'status', 'label'))->toBe([EntryKind::Http->value, 2000, 200, 'api.test']);
    expect($query->int('kind'))->toBe(EntryKind::Query->value);
    expect($second->get('kind', 'start_us', 'duration_us', 'status', 'label'))
        ->toBe([EntryKind::Http->value, Clock::$now - 7000, 7000, 503, '']);
});

test('outgoing requests share the limit of the queries', function () {
    $entry = entry();
    for ($i = 0; $i < 1200; $i++) {
        $entry->httpRequest(1, (string) $i, 200);
    }
    $frames = Frame::all($entry->finish(200)->bytes);
    expect($frames)->toHaveCount(1001);
    expect($frames[0]->int('http_count'))->toBe(1200);
    expect($frames[0]->has(Flag::MISSING_DETAILS))->toBeTrue();
});

// An error forces its trace to be kept: what follows inherits that, as well as the queue and the attempt.
test('what follows a job belongs to the same trace', function (int $status, int $percent, int $kept) {
    $job = entry(EntryKind::Job, 'App\\Jobs\\Send', kept: false, origin: new Origin('web-1', 'v7'));
    $job->fromQueue('high', 3, Clock::seconds(-5_000_000));
    $job->user = 12_345_678;
    $first = Frame::first($job->finish($status)->bytes);
    $followUp = $job->followUp();
    expect($followUp->hasFailed())->toBeFalse();
    $next = Frame::first($followUp->finish(200)->bytes);
    $same = ['trace_id', 'kind', 'key', 'label', 'attempt', 'queue', 'user', 'server', 'release'];
    expect($next->get(...$same))->toBe($first->get(...$same));
    expect($next->id('entry_id'))->not->toBe($first->id('entry_id'));
    expect($next->get('sample_percent', 'flags', 'waited_us'))->toBe([$percent, Flag::COUNTED | $kept, 0]);
})->with([[200, 0, 0], [500, 100, Flag::KEPT]]);

// Frame refuses the texts that the server would refuse, with the whole entry.
test('every text is cut at the limit of the protocol', function () {
    $long = str_repeat('A', 300);
    $job = entry(EntryKind::Job, str_repeat('a', 5000), origin: new Origin($long, $long));
    $job->fromQueue($long, 1);
    try {
        eval("final class $long extends Exception {} throw new $long(str_repeat('word ', 400));");
    } catch (Exception $error) {
        $job->report($error);
    }
    expect(Frame::first($job->finish(200)->bytes)->has(Flag::CUT_TEXT))->toBeTrue();
    // The label is short: only the error is cut.
    $request = entry();
    $request->report(new LogicException(str_repeat('word ', 400)));
    expect(Frame::first($request->finish(200)->bytes)->has(Flag::CUT_TEXT))->toBeTrue();
});

test('two long names that begin in the same way are told apart', function () {
    $key = static fn (string $end): string => Frame::first(entry(label: str_repeat('a', 5000).$end)->finish(200)->bytes)->id('key');
    expect($key('b'))->not->toBe($key('c'));
});

test('labels are repaired', function () {
    expect(Frame::first(entry(label: "GET /caf\xe9\n\u{85}{id}")->finish(200)->bytes)->text('label'))->toBe('GET /caf?  {id}');
    expect(Frame::first(entry(label: '')->finish(200)->bytes)->text('label'))->toBe('[unknown]');
});
