<?php

declare(strict_types=1);

use GuzzleHttp\Client;
use Illuminate\Support\Str;
use Symfony\Component\Finder\Finder;
use Symfony\Component\Process\Process;
use Veille\Entries\Entry;
use Veille\Entries\Flag;
use Veille\Tests\Support\Fpm;
use Veille\Tests\Support\Frame;
use Veille\Tests\Support\FreshApplication;
use Veille\Tests\Support\Listener;
use Veille\Tests\Support\Port;
use Veille\Tests\Support\Processes;

// The package as Composer publishes it, in a new Laravel application.

beforeAll(function () {
    freshApplication();
});

afterAll(function () {
    freshApplication()->delete();
});

/** Created once: it takes a few seconds. */
function freshApplication(): FreshApplication
{
    static $application = FreshApplication::laravel();

    return $application;
}

beforeEach(function () {
    $this->processes = new Processes;
});

afterEach(fn () => $this->processes->stop());

it('publishes the code that runs in the application, and nothing else', function () {
    $files = array_keys(iterator_to_array(new Finder()->files()->in(freshApplication()->package)->ignoreDotFiles(false)->depth('== 0')));
    $folders = array_keys(iterator_to_array(new Finder()->directories()->in(freshApplication()->package)->ignoreDotFiles(false)->depth('== 0')));

    expect(array_map(basename(...), $files))->toEqualCanonicalizing(['composer.json', 'LICENSE', 'README.md'])
        ->and(array_map(basename(...), $folders))->toEqualCanonicalizing(['config', 'src']);
});

it('works with the oldest Laravel that it accepts', function () {
    $requirement = Str::match('/"laravel\/framework": "<([\d.]+)"/', (string) file_get_contents(__DIR__.'/../../composer.json'));
    $application = FreshApplication::laravel("$requirement.0");
    try {
        // In vendor/, unlike in the other tests: Laravel 13.16 refused there what the package registers.
        $commands = $application->command([], 'dev:list')->mustRun()->getOutput();
        $version = $application->command([], '--version')->mustRun()->getOutput();
        $veille = new Listener("$application->directory/oldest.sock");
        // Not a request: with PHP 8.6, this Laravel answers none, even without this package.
        $application->command(['VEILLE_SOCKET' => "$application->directory/oldest.sock"], 'inspire')->mustRun();
        $entries = $veille->frames()->entries();
        $veille->stop();
    } finally {
        $application->delete();
    }

    expect($commands)->toContain('artisan veille')
        ->and($version)->toContain("$requirement.0")
        ->and($entries->rows('label', 'status'))->toBe([['artisan inspire', 200]]);
});

it('says whether this account reaches Veille', function () {
    $socket = freshApplication()->directory.'/check.sock';
    $check = freshApplication()->command(['VEILLE_SOCKET' => $socket], 'veille:check');

    expect($check->run())->toBe(1);
    $veille = new Listener($socket);
    expect($check->run())->toBe(0)
        ->and($check->getOutput())->toContain('connected to Veille');
    $veille->stop();
});

it('sends the requests of PHP-FPM, with the queries of the session and the view that repeats one', function () {
    $folder = freshApplication()->directory;
    $root = freshApplication()->root;
    copy(__DIR__.'/../../workbench/resources/views/names.blade.php', "$root/resources/views/names.blade.php");
    file_put_contents("$root/routes/web.php", "Route::view('/names', 'names');\n", FILE_APPEND);
    $veille = new Listener("$folder/fpm-events.sock");
    $fpm = new Fpm($root, $folder, ['VEILLE_SOCKET' => "$folder/fpm-events.sock"]);
    $this->processes->start($fpm->process(requests: 2));
    $this->processes->waitUntil($fpm->isReady(...));

    $bodies = [];
    for ($i = 0; $i < 3; $i++) {
        $bodies[] = $fpm->get('/?password='.CANARY, ['HTTP_COOKIE' => 'session='.CANARY])->getBody();
    }
    $fpm->get('/names');
    $this->processes->waitUntil(fn (): bool => $veille->frames()->entries()->count() === 4);
    $bytes = $veille->bytes();
    $entries = $veille->frames()->entries();
    $veille->stop();

    expect($bodies)->each->toContain('Laravel')
        ->and($entries->rows('label', 'status'))->toBe([['GET /', 200], ['GET /', 200], ['GET /', 200], ['GET /names', 200]])
        ->and($entries->min(fn ($entry): int => $entry->int('query_count')))->toBeGreaterThan(0)
        ->and($entries->last()?->text('repeat_location'))->toBe('resources/views/names.blade.php')
        ->and($bytes)->not->toContain(CANARY);
})->skip(fn (): bool => Fpm::binary() === null, 'PHP-FPM is not installed');

it('sends each request of a worker of Octane, and what follows its response', function () {
    $socket = freshApplication()->directory.'/octane.sock';
    $veille = new Listener($socket);
    $requests = ['GET /up', 'GET /fail', 'GET /outer', 'PROPFIND /folder', 'GET /after/inner', 'GET /names', 'GET /missing'];

    new Process([PHP_BINARY, __DIR__.'/../Fixtures/octane.php', ...$requests], freshApplication()->root, [
        'SESSION_DRIVER' => 'array',
        'VEILLE_SOCKET' => $socket,
        'VEILLE_MASK_MESSAGES' => 'true',
    ])->mustRun();
    $entries = $veille->frames()->entries();
    $bytes = $veille->bytes();
    $veille->stop();

    $error = Flag::KEPT | Flag::EXCEPTION;
    expect($entries->rows('label', 'status', 'query_count', 'flags', 'message'))->toBe([
        ['GET /up', 200, 0, Flag::KEPT, ''],
        ['GET /fail', 500, 0, $error, '[masked]'],
        // The inner request belongs to the one that calls it.
        ['GET /outer', 200, 3, Flag::KEPT, ''],
        // A method out of the list comes from the client: it is not copied.
        ['HTTP /folder', 200, 0, Flag::KEPT, ''],
        ['GET /after/{how}', 200, 0, Flag::KEPT, ''],
        ['GET /after/{how}', Entry::ERROR_ONLY, 1, $error | Flag::COUNTED, '[masked]'],
        ['GET /names', 200, 5, Flag::KEPT, ''],
        ['HTTP (unmatched route)', 404, 0, Flag::KEPT, ''],
    ])->and($bytes)->not->toContain(CANARY);
    foreach ($entries->reject(fn (Frame $entry): bool => $entry->has(Flag::COUNTED)) as $entry) {
        expect($entry->int('duration_us'))->toBeBetween(50_000, 5_000_000);
    }
});

it('sends nothing for a worker of Octane that serves no request', function () {
    $socket = freshApplication()->directory.'/octane.sock';
    $veille = new Listener($socket);

    new Process([PHP_BINARY, __DIR__.'/../Fixtures/octane.php'], freshApplication()->root, ['VEILLE_SOCKET' => $socket])->mustRun();
    $frames = $veille->frames();
    $veille->stop();

    expect($frames)->toBeEmpty();
});

it('runs next to another Veille, and starts again when the application is deployed', function () {
    $application = freshApplication();
    $binary = (string) getenv('VEILLE_BINARY');
    // Another application of this machine already has the default port. Veille refuses a folder that all can write to, as the
    // tests of PHP-FPM leave theirs under root.
    mkdir($other = "$application->directory/other", 0755);
    $this->processes->start(new Process([$binary], env: ['VEILLE_DATA' => "$other/data", 'VEILLE_SOCKET' => "$other/events.sock"]));
    $this->processes->waitUntil(fn (): bool => Port::isOpen('127.0.0.1:8345'));

    // The settings come from the .env file, even when they are cached.
    $application->configure(['VEILLE_BINARY' => $binary, 'VEILLE_PASSWORD' => 'APasswordOf22Letters00']);
    expect($application->command([], 'dev:list')->mustRun()->getOutput())->toContain('artisan veille');
    $application->command([], 'config:cache')->mustRun();
    $veille = $this->processes->start($application->command([], 'veille'));
    $isReady = fn (): bool => $application->command([], 'veille:check')->run() === 0;
    $this->processes->waitUntil($isReady);
    $url = $application->command([], 'veille:url')->mustRun()->getOutput();
    expect($url)->toStartWith('http://veille:APasswordOf22Letters00@')->not->toContain(':8345');

    $address = '127.0.0.1:'.Port::free();
    $this->processes->start(new Process([PHP_BINARY, '-S', $address, '-t', "$application->root/public"], $application->root));
    $this->processes->waitUntil(fn (): bool => Port::isOpen($address));
    $http = new Client;
    $hits = fn (): int => (int) Str::match('/"hits":(\d+)/', (string) $http->get(trim($url).'api/routes')->getBody());
    $http->get("http://$address/");
    $this->processes->waitUntil(fn (): bool => $hits() === 1);

    // A deployment stops it, and its process manager starts it again.
    $application->command([], 'reload')->mustRun();
    expect($veille->wait())->toBe(0);
    $this->processes->waitUntil($isReady);
    expect($application->command([], 'veille:url')->mustRun()->getOutput())->toBe($url);
    $http->get("http://$address/");
    $this->processes->waitUntil(fn (): bool => $hits() === 2);

    new Process(['git', 'init', '--quiet'], $application->root)->mustRun();
    expect(new Process(['git', 'check-ignore', '--quiet', 'storage/veille/data'], $application->root)->run())->toBe(0);
    $application->command([], 'config:clear')->mustRun();
})->skip(fn (): bool => ! is_executable((string) getenv('VEILLE_BINARY')), 'VEILLE_BINARY does not name a veille binary');
