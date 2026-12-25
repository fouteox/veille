<?php

declare(strict_types=1);

use Veille\Entries\ApplicationName;
use Veille\Entries\Entry;
use Veille\Entries\EntryKind;
use Veille\Entries\Flag;
use Veille\Entries\Origin;
use Veille\Entries\ScheduleAnnouncement;
use Veille\Entries\TraceContext;
use Veille\Tests\Support\Clock;
use Veille\Tests\Support\Protocol;

// The exact bytes, which the tests of the server read on their side.

beforeEach(function () {
    Clock::fixIdentifiers(7);
});

test('kinds and flags have the numbers of the protocol', function () {
    $lowercase = static fn (array $names): array => array_change_key_case($names);
    expect($lowercase(array_column(EntryKind::cases(), 'value', 'name')))->toBe(Protocol::read()->kinds);
    expect($lowercase(new ReflectionClass(Flag::class)->getConstants()))->toBe(Protocol::read()->bits);
});

test('an entry gives the expected bytes', function (Entry $entry, int $status, string ...$vectors) {
    $known = Protocol::read()->vectors;
    expect(bin2hex($entry->finish($status, 1000)->bytes))
        ->toBe(implode('', array_map(static fn (string $name): string => $known[$name], $vectors)));
})->with([
    'entry' => [fn () => orders(), 200, 'entry'],
    'entry that is not kept' => [fn () => orders(kept: false), 200, 'discarded'],
    'line of the log' => [fn () => withLog(), 500, 'entry_failed', 'log'],
    'queries' => [fn () => withQueries(), 200, 'entry_with_queries', 'query_first', 'query_repeated'],
    'failed query' => [fn () => withFailedQuery(), 500, 'exception', 'query_refused'],
    'outgoing requests' => [fn () => withOutgoingRequests(), 200, 'entry_with_http', 'http', 'http_unanswered'],
    'job' => [fn () => requeuedJob(), 500, 'job'],
    'command' => [fn () => scheduledCommand(), 200, 'command'],
]);

// 1,001 queries: the last one is missing, and the count stays right.
test('missing details are announced', function () {
    $entry = orders();
    for ($i = 0; $i <= Protocol::read()->trace['max_details']; $i++) {
        $entry->query(0, 'select 1');
    }
    expect(bin2hex($entry->finish(200, 1000)->bytes))->toStartWith(Protocol::read()->vectors['missing_details']);
});

test('a schedule gives the expected bytes', function () {
    $announcement = new ScheduleAnnouncement;
    $announcement->add('backup', 1_700_006_400);
    $announcement->add('artisan report', 1_700_000_060);
    expect(bin2hex($announcement->encode()))->toBe(Protocol::read()->vectors['schedule']);
});

test('a name gives the expected bytes, on one line', function () {
    $expected = Protocol::read()->vectors['application'];
    foreach (['Shop', " Shop\n\u{85}"] as $name) {
        expect(bin2hex(ApplicationName::encode($name)))->toBe($expected);
    }
    expect(ApplicationName::encode("\n"))->toBe('');
    expect(strlen(ApplicationName::encode(str_repeat('é', 200))))->toBe(8 + 254);
});

function orders(bool $kept = true, Origin $origin = new Origin): Entry
{
    return new Entry(EntryKind::Request, 'GET /orders', new TraceContext(9, $kept ? 100 : 0, $kept), $origin);
}

function withLog(): Entry
{
    $entry = orders();
    $entry->log('warning', 'Stock is low, one left');

    return $entry;
}

function withQueries(): Entry
{
    $entry = orders();
    Clock::advance(100);
    foreach ([2, 3] as $durationUs) {
        $entry->query($durationUs, 'select * from "users" where "id" = ?', 'pgsql');
    }

    return $entry;
}

function withFailedQuery(): Entry
{
    $error = errorAt('/srv/app/Order.php', 12, 'Order "A-17" refused', errorAt('/srv/app/Order.php', 12));
    $entry = orders(kept: false, origin: new Origin(root: '/srv'));
    $entry->query(0, 'select * from "users" where "id" = 4', 'pgsql', $error);
    $entry->report($error);

    return $entry;
}

/** A masked host, then the same without a response: its text is sent only once. */
function withOutgoingRequests(): Entry
{
    $entry = orders();
    foreach ([204, Entry::NO_RESPONSE] as $status) {
        Clock::advance(40);
        $entry->httpRequest(40, 'o4505123456.api.test:8443', $status);
    }

    return $entry;
}

function requeuedJob(): Entry
{
    $job = new Entry(EntryKind::Job, 'App\Jobs\Send', new TraceContext(9, 100, true), new Origin('web-1', '4f1c2a9'));
    $job->fromQueue('high', 2, 1_699_999_998.5);
    $job->user = 0x0123456789ABCDEF;
    $job->requeued = true;

    return $job;
}

function scheduledCommand(): Entry
{
    $command = new Entry(EntryKind::Command, 'artisan report', new TraceContext(9, 100, true));
    $command->counted = true;

    return $command;
}
