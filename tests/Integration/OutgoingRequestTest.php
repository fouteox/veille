<?php

declare(strict_types=1);

use Symfony\Component\Process\Process;
use Veille\Entries\Entry;
use Veille\Entries\EntryKind;
use Veille\Tests\Support\Application;
use Veille\Tests\Support\Frame;
use Veille\Tests\Support\Port;

it('sends each outgoing request with its real result, and only its host', function (string $client) {
    $host = '127.0.0.1:'.Port::free();
    $application = new Application(['WORKBENCH_SERVICE' => 'http://'.CANARY.':'.CANARY."@$host"]);
    // Several at once, for the requests that the application sends together.
    $application->processes->start(new Process([PHP_BINARY, '-S', $host, __DIR__.'/../Fixtures/service.php'], env: ['PHP_CLI_SERVER_WORKERS' => '4']));
    $application->processes->waitUntil(fn (): bool => Port::isOpen($host));

    $application->artisan('report', $client)->mustRun();
    $frames = $application->settle();
    $bytes = $application->veille->bytes();
    $application->stop();

    // The entry comes first, then its requests in the order of their ends.
    $entry = $frames->entries(EntryKind::Command)->firstOrFail();
    $requests = $frames->details(EntryKind::Http);
    $labels = $frames->labels();
    // Each hop of a redirect counts. The request that is too slow ends before those sent with it.
    $statuses = $client === 'laravel'
        ? [200, 503, 503, 302, 200, Entry::NO_RESPONSE, 200, 200]
        : [200, 503, 302, 200, 200, 200, Entry::NO_RESPONSE];
    expect($requests->map(fn (Frame $request): array => [$labels[$request->id('key')], $request->int('status')])->all())->toBe([
        ...array_map(fn (int $status): array => [$host, $status], $statuses),
        ['127.0.0.1:1', Entry::NO_RESPONSE],
    ]);
    [$first, $second] = $requests->all();
    expect($second->int('start_us'))->toBeGreaterThanOrEqual($first->int('start_us') + $first->int('duration_us'));
    foreach ($requests->filter(fn (Frame $request): bool => $request->int('status') === 200)->take(-2) as $slow) {
        expect($slow->int('duration_us'))->toBeBetween(150_000, 1_000_000);
    }
    expect($entry->get('kind', 'http_count', 'http_us'))
        ->toBe([EntryKind::Command->value, $requests->count(), $requests->sum(fn (Frame $request): int => $request->int('duration_us'))])
        ->and($bytes)->not->toContain(CANARY);
})->with(['the Http client of Laravel' => 'laravel', 'a package that uses Guzzle' => 'package']);
