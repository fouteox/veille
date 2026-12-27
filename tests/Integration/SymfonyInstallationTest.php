<?php

declare(strict_types=1);

use GuzzleHttp\Client;
use Illuminate\Support\Str;
use Symfony\Component\Messenger\Exception\UnrecoverableMessageHandlingException;
use Symfony\Component\Process\Process;
use Veille\Entries\EntryKind;
use Veille\Entries\Flag;
use Veille\Tests\Support\Fpm;
use Veille\Tests\Support\FreshApplication;
use Veille\Tests\Support\Listener;
use Veille\Tests\Support\Port;
use Veille\Tests\Support\Processes;

// The package as Composer publishes it, in a new Symfony application: the oldest that it accepts, then the last one.

const VERSIONS = ['7.4.*', '^8.2'];

afterAll(function () {
    foreach (VERSIONS as $version) {
        symfonyApplication($version)->delete();
    }
});

/** Created once: it takes a few seconds. */
function symfonyApplication(string $version): FreshApplication
{
    static $applications = [];

    return $applications[$version] ??= FreshApplication::symfony($version);
}

beforeEach(function () {
    $this->processes = new Processes;
});

afterEach(fn () => $this->processes->stop());

it('is installed by one command, without Laravel', function (string $version) {
    $root = symfonyApplication($version)->root;

    expect((string) file_get_contents("$root/config/bundles.php"))->toContain('Veille\VeilleBundle::class')
        ->and("$root/vendor/laravel")->not->toBeDirectory()
        ->and("$root/vendor/illuminate")->not->toBeDirectory()
        ->and(symfonyApplication($version)->command([], 'veille:check')->run())->toBe(1);
})->with(VERSIONS);

it('sends the requests of PHP-FPM, however they end', function (string $version) {
    $folder = symfonyApplication($version)->directory;
    $veille = new Listener("$folder/fpm-events.sock");
    $fpm = new Fpm(symfonyApplication($version)->root, $folder, ['VEILLE_SOCKET' => "$folder/fpm-events.sock"]);
    $this->processes->start($fpm->process(requests: 3));
    $this->processes->waitUntil($fpm->isReady(...));

    foreach (['/orders?token='.CANARY, '/orders/42', '/memory', '/exit', '/stream', '/missing'] as $uri) {
        $fpm->get($uri);
    }
    $this->processes->waitUntil(fn (): bool => $veille->frames()->entries()->count() === 6);
    $entries = $veille->frames()->entries();
    $bytes = $veille->bytes();
    $veille->stop();

    expect($entries->rows('label', 'status', 'exception_class', 'message', 'repeat_location'))->toBe([
        ['GET /orders', 200, '', '', 'templates/orders.html.twig:4'],
        ['GET /orders/{id}', 500, 'LogicException', 'Order 42 is locked', ''],
        ['GET /memory', 500, 'Symfony\Component\ErrorHandler\Error\OutOfMemoryError', $entries[2]->text('message'), ''],
        ['GET /exit', 202, '', '', ''],
        ['GET /stream', 500, 'LogicException', 'The disk is gone', ''],
        ['HTTP (unmatched route)', 404, '', '', ''],
    ])->and($entries[1]->text('stack'))->toStartWith('src/Controller/ShopController.php:')
        ->and($bytes)->not->toContain(CANARY);
})->with(VERSIONS)->skip(fn (): bool => Fpm::binary() === null, 'PHP-FPM is not installed');

it('sends the commands, however they end', function (string $version) {
    $folder = symfonyApplication($version)->directory;
    $veille = new Listener("$folder/commands.sock");
    foreach (['success', 'failure', 'exit', 'throw'] as $end) {
        symfonyApplication($version)->command(['VEILLE_SOCKET' => "$folder/commands.sock"], 'app:import', $end)->run();
    }
    $entries = $veille->frames()->entries();
    $veille->stop();

    expect($entries->rows('label', 'status', 'query_count', 'exception_class'))->toBe([
        ['console app:import', 200, 1, ''],
        ['console app:import', 500, 1, ''],
        ['console app:import', 500, 1, ''],
        ['console app:import', 500, 1, 'LogicException'],
    ])->and($entries->every(fn ($entry): bool => $entry->has(Flag::KEPT)))->toBeTrue();
})->with(VERSIONS);

it('sends the messages and the scheduled tasks of a worker', function (string $version) {
    $application = symfonyApplication($version);
    $folder = $application->directory;
    $settings = ['VEILLE_SOCKET' => "$folder/worker.sock"];
    $veille = new Listener("$folder/worker.sock");
    $fpm = new Fpm($application->root, $folder, $settings);
    $this->processes->start($fpm->process(requests: 1));
    $this->processes->waitUntil($fpm->isReady(...));
    $fpm->get('/pay/'.CANARY);

    // The message, then one task: each second gives another one.
    $application->command($settings, 'messenger:consume', 'async', 'scheduler_default', '--limit=2', '--time-limit=20')->mustRun();
    $frames = $veille->frames();
    $bytes = $veille->bytes();
    $veille->stop();

    $request = $frames->entries(EntryKind::Request)->sole();
    $job = $frames->entries(EntryKind::Job)->sole();
    expect($job->get('label', 'queue', 'status', 'http_count', 'exception_class', 'message'))
        ->toBe(['App\Message\SendInvoice', 'async', 500, 1, UnrecoverableMessageHandlingException::class, 'No mail server'])
        ->and($job->id('trace_id'))->toBe($request->id('trace_id'))
        ->and($frames->entries(EntryKind::Task)->sole()->get('label', 'status', 'query_count'))->toBe(['App\Scheduler\CleanUp', 200, 1])
        ->and(array_map(static fn (int $date): string => gmdate('H:i', $date), $frames->schedule()->tasks()))->toBe(['console app:import' => '03:00'])
        ->and($bytes)->not->toContain(CANARY);
})->with(VERSIONS)->skip(fn (): bool => Fpm::binary() === null, 'PHP-FPM is not installed');

it('starts Veille, then again when the application is deployed', function () {
    $application = symfonyApplication('^8.2');
    $application->configure(['VEILLE_BINARY' => (string) getenv('VEILLE_BINARY'), 'VEILLE_PASSWORD' => 'APasswordOf22Letters00']);
    $veille = $this->processes->start($application->command([], 'veille'));
    $isReady = fn (): bool => $application->command([], 'veille:check')->run() === 0;
    $this->processes->waitUntil($isReady);
    $url = $application->command([], 'veille:url')->mustRun()->getOutput();

    $address = '127.0.0.1:'.Port::free();
    $this->processes->start(new Process([PHP_BINARY, '-S', $address, '-t', "$application->root/public"], $application->root));
    $this->processes->waitUntil(fn (): bool => Port::isOpen($address));
    $http = new Client;
    $hits = fn (): int => (int) Str::match('/"hits":(\d+)/', (string) $http->get(trim($url).'api/routes')->getBody());
    $http->get("http://$address/orders");
    $this->processes->waitUntil(fn (): bool => $hits() === 1);

    // What a deployment does: neither removes the data.
    $application->command([], 'cache:clear')->mustRun();
    $application->command([], 'veille:restart')->mustRun();
    expect($veille->wait())->toBe(0);
    $this->processes->waitUntil($isReady);
    // It waits for the dashboard, which opens after the socket.
    expect($application->command([], 'veille:url')->mustRun()->getOutput())->toBe($url);
    $http->get("http://$address/orders");
    $this->processes->waitUntil(fn (): bool => $hits() === 2);

    new Process(['git', 'init', '--quiet'], $application->root)->mustRun();
    expect(new Process(['git', 'check-ignore', '--quiet', 'var/share/prod/veille/data'], $application->root)->run())->toBe(0);
})->skip(fn (): bool => ! is_executable((string) getenv('VEILLE_BINARY')), 'VEILLE_BINARY does not name a veille binary');
