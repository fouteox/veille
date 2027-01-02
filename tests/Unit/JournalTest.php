<?php

declare(strict_types=1);

use Illuminate\Filesystem\Filesystem;
use Veille\Entries\Entry;
use Veille\Entries\EntryKind;
use Veille\Entries\Flag;
use Veille\Entries\TraceContext;
use Veille\Recorders\Journal;
use Veille\Tests\Support\Clock;
use Veille\Tests\Support\Directory;
use Veille\Tests\Support\Listener;
use Veille\Tests\Support\Protocol;
use Veille\Transport;

beforeEach(function () {
    $this->directory = Directory::temporary();
    $this->veille = new Listener("$this->directory/events.sock");
    $this->journal = new Journal(new Transport("$this->directory/events.sock"), '/srv/app');
    // Not kept: its lines are sent all the same.
    $this->entry = new Entry(EntryKind::Request, 'GET /orders', new TraceContext(9, 0, false));
});

afterEach(function () {
    $this->veille->stop();
    new Filesystem()->deleteDirectory($this->directory);
});

test('a line gives the expected bytes', function () {
    Clock::fixIdentifiers(7);
    $entry = new Entry(EntryKind::Request, 'GET /orders', new TraceContext(9, 0, false));
    $this->journal->write($entry, 'warning', 'Stock is low, one left', []);
    $this->journal->flush();

    expect(bin2hex($this->veille->bytes()))->toBe(Protocol::read()->vectors['line']);
});

test('lines wait for the end of their entry, and keep their own time and context', function () {
    $this->journal->write($this->entry, 'info', 'Order 290255 of "Smith"', ['user' => 4821, 'name' => 'Smith']);
    Clock::advance(50);
    $this->journal->write($this->entry->followUp(), 'verbose', 'Read /srv/app/storage/a.csv', []);
    $this->journal->write($this->entry, 'info', '', []);
    expect($this->veille->bytes())->toBe('');

    $this->journal->flush();
    $this->journal->flush();

    // What follows an entry belongs to it: the follow-up itself may never be sent.
    [$trace, $id, $flags] = [9, $this->entry->id, Flag::KEPT | Flag::DETAIL];
    expect($this->veille->frames()->rows('trace_id', 'entry_id', 'start_us', 'status', 'sample_percent', 'flags', 'label'))->toBe([
        [$trace, $id, Clock::START, 200, 100, $flags, 'Order 290255 of ? user=4821 name=?'],
        [$trace, $id, Clock::START + 50, 200, 100, $flags, 'Read storage/a.csv'],
    ]);
});

test('lines written outside any entry are read together, until they are sent', function () {
    foreach (['a', 'b'] as $message) {
        $this->journal->write(null, 'info', $message, []);
    }
    $this->journal->flush();
    $this->journal->write(null, 'info', 'c', []);
    $this->journal->flush();

    $ids = $this->veille->frames()->rows('trace_id', 'entry_id');
    expect($ids[0])->toBe($ids[1])->not->toBe($ids[2]);
});

test('a worker that logs between its jobs sends these lines at the same pace', function () {
    $this->journal->write(null, 'info', 'a', []);
    Clock::advance(1_000_001);
    expect($this->veille->bytes())->toBe('');
    $this->journal->write(null, 'info', 'b', []);

    expect($this->veille->frames()->rows('label'))->toBe([['a'], ['b']]);
});

test('a long entry sends its lines before its end', function (int $lines, string $message, int $gapUs, array $context = []) {
    for ($i = 0; $i < $lines - 1; $i++) {
        $this->journal->write($this->entry, 'info', $message, $context);
    }
    expect($this->veille->bytes())->toBe('');
    Clock::advance($gapUs);
    $this->journal->write($this->entry, 'info', $message, $context);
    expect($this->veille->frames())->toHaveCount($lines);
    // The next ones wait again.
    $this->journal->write($this->entry, 'info', $message, $context);
    expect($this->veille->frames())->toHaveCount($lines);
})->with([
    'many lines' => [500, 'Order paid', 0],
    'long lines' => [8, str_repeat('word ', 2000), 0],
    'long contexts' => [20, 'Order paid', 0, array_fill_keys(array_map(static fn (int $i): string => str_repeat('k', 60).$i, range(10, 59)), 10)],
    'a long entry' => [2, 'Order paid', 1_000_001],
]);

test('a long entry sends its lines at once, but not one by one', function () {
    $write = function (string $message, int $afterUs): int {
        Clock::advance($afterUs);
        $this->journal->write($this->entry, 'info', $message, []);

        return count($this->veille->frames());
    };
    expect($write('a', 1_000_001))->toBe(1)
        ->and($write('b', 500_000))->toBe(1)
        ->and($write('c', 500_001))->toBe(3);
});

test('the first line of a job does not wait: it may be the last one before the job is killed', function () {
    $write = fn (string $message) => $this->journal->write(new Entry(EntryKind::Job, 'Import', new TraceContext(9, 0, false)), 'info', $message, []);
    $write('a');
    $write('b');
    expect($this->veille->frames()->rows('label'))->toBe([['a']]);

    // The end of a job, just before the next one.
    $this->journal->flush();
    Clock::advance(1_000_001);
    $this->journal->flush();
    $write('c');
    expect($this->veille->frames()->rows('label'))->toBe([['a'], ['b'], ['c']]);
});

test('a text too long to be read whole is said to be cut, whatever is left of it', function () {
    $this->journal->write($this->entry, 'info', 'Read '.str_repeat('x', 9000), ['id' => 1]);
    $this->journal->flush();

    expect($this->veille->frames()->rows('flags', 'label'))->toBe([[Flag::KEPT | Flag::DETAIL | Flag::CUT_TEXT, 'Read id=1']]);
});

test('a forked process leaves its lines to its parent', function () {
    $this->journal->write($this->entry, 'info', 'parent', []);
    $pid = pcntl_fork();
    if ($pid === 0) {
        $this->journal->flush();
        $this->journal->write($this->entry, 'info', 'child', []);
        $this->journal->flush();
        posix_kill(posix_getpid(), SIGKILL);
    }
    pcntl_waitpid($pid, $status);
    $this->journal->flush();

    expect($this->veille->frames()->rows('label'))->toEqualCanonicalizing([['parent'], ['child']]);
});

test('lines that Veille does not receive are counted', function () {
    $this->journal = new Journal(new Transport("$this->directory/absent.sock"));
    // An empty line is never sent.
    foreach (['a', '', 'b'] as $message) {
        $this->journal->write($this->entry, 'info', $message, []);
    }
    $this->journal->flush();
    expect(file_get_contents("$this->directory/absent.sock.lost"))->toBe(pack('N', 2));
});
