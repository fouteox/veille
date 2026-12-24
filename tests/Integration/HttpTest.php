<?php

declare(strict_types=1);

use GuzzleHttp\Exception\TransferException;
use Veille\Entries\Entry;
use Veille\Entries\EntryKind;
use Veille\Entries\Flag;
use Veille\Tests\Support\Application;
use Veille\Tests\Support\Frames;

const FATAL_ERROR = 'Symfony\Component\ErrorHandler\Error\FatalError';

beforeEach(function () {
    // Only an error keeps its details.
    $this->application = new Application(['VEILLE_SAMPLE_PERCENT' => '0']);
    $this->url = $this->application->serve();
});

afterEach(fn () => $this->application->stop());

it('sends a request that a process does not finish, even when the client is gone', function (string $how, int $status, string $class) {
    // Too short to wait for the response.
    expect(fn () => $this->application->get("$this->url/die/$how", 0.05))->toThrow(TransferException::class);

    $frames = $this->application->received(fn (Frames $frames): bool => $frames->isNotEmpty());

    expect($frames->firstOrFail()->get('label', 'status', 'exception_class'))->toBe(['GET /die/{how}', $status, $class]);
})->with([
    'exit' => ['exit', 200, ''],
    'memory' => ['memory', 500, FATAL_ERROR],
]);

it('sends a request with what precedes its route', function () {
    $this->application->get("$this->url/shops/unknown");

    expect($this->application->settle()->entries()->rows('label', 'status', 'query_count'))->toBe([['HTTP (unmatched route)', 404, 2]]);
});

it('sends once, in the same trace, an error that comes after the response', function (string $how, array $expected) {
    expect($this->application->get("$this->url/after/$how"))->toStartWith('ok');

    $entries = $this->application->settle()->entries();
    $page = $entries->firstOrFail();
    $rest = $entries->skip(1);

    expect($page->get('status', 'exception_class', 'flags'))->toBe([200, '', 0])
        ->and($rest->rows('kind', 'status', 'exception_class', 'query_count', 'flags'))->toBe($expected);
    foreach ($rest as $entry) {
        expect($entry->id('trace_id'))->toBe($page->id('trace_id'));
        if ($entry->isEntry(EntryKind::Request)) {
            expect($entry->text('label'))->toBe($page->text('label'));
        }
    }
})->with(function (): array {
    $after = static fn (string $class, int $queries = 0): array => [EntryKind::Request->value, Entry::ERROR_ONLY, $class, $queries, Flag::KEPT | Flag::EXCEPTION | Flag::COUNTED];

    return [
        'defer' => ['defer', [$after('DomainException', 1)]],
        'terminating' => ['terminating', [$after('DomainException')]],
        // Laravel throws the exception of the job again, which already gave it.
        'job' => ['job', [[EntryKind::Job->value, 500, 'DomainException', 0, Flag::KEPT | Flag::EXCEPTION]]],
        'memory' => ['memory', [$after(FATAL_ERROR)]],
        'loop' => ['loop', array_fill(0, 10, $after('DomainException'))],
        'log' => ['log', [$after('Log::error')]],
        'nothing' => ['nothing', []],
    ];
});

it('sends an error that interrupts the response', function (string $how, string $class) {
    expect($this->application->get("$this->url/stream/$how"))->toStartWith('ok');

    $entries = $this->application->settle()->entries();

    expect($entries)->toHaveCount(1)
        ->and($entries->firstOrFail()->get('status', 'exception_class'))->toBe([200, $class]);
})->with([
    'exception' => ['exception', 'DomainException'],
    'memory' => ['memory', FATAL_ERROR],
]);
