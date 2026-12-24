<?php

declare(strict_types=1);

use Illuminate\Config\Repository;
use Illuminate\Contracts\Events\Dispatcher;
use Illuminate\Foundation\DevCommands;
use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Route;
use Illuminate\Support\ServiceProvider;
use phpmock\Mock;
use Veille\GuzzleHandler;
use Veille\Installation\Installation;
use Veille\Recorders\EntryTracker;
use Veille\VeilleServiceProvider;

// The tests cannot write to /run, where Docker may run a Veille. PHP remembers the first function it finds: this one must
// exist before.
$docker = static fn (bool $isRunning): Mock => new Mock(
    'Veille\Installation',
    'stream_socket_client',
    static fn (string $address): mixed => $isRunning && $address === 'unix:///run/veille/events.sock' ? fopen('php://memory', 'r') : false,
);
$docker(false)->define();

it('publishes its settings', function () {
    expect(ServiceProvider::pathsToPublish(VeilleServiceProvider::class, 'veille-config'))->toHaveCount(1)
        ->each->toBe(config_path('veille.php'));
});

it('gives its new settings to an application that published the previous ones', function () {
    config(['veille' => ['fpm_persistent' => true, 'settings' => ['VEILLE_LISTEN' => '127.0.0.1:9000']]]);

    new VeilleServiceProvider(app())->register();

    expect(config('veille.fpm_persistent'))->toBeTrue()
        ->and(config('veille.settings.VEILLE_LISTEN'))->toBe('127.0.0.1:9000')
        ->and(config('veille.settings'))->toHaveKey('VEILLE_REPOSITORY');
});

it('restarts with the application', function () {
    expect(ServiceProvider::$reloadCommands)->toContain('veille:restart');
});

it('starts Veille with "composer dev", unless something else already runs one', function () use ($docker) {
    config(['veille.socket' => null]);
    $commands = function (): array {
        new ReflectionClass(DevCommands::class)->setStaticPropertyValue('commands', []);
        new VeilleServiceProvider(app())->boot();

        return array_column(DevCommands::commands(), 'command');
    };

    try {
        $docker(false)->enable();
        expect($commands())->toContain('php artisan veille');
        config(['veille.socket' => '/srv/veille/events.sock']);
        expect($commands())->not->toContain('php artisan veille');
        config(['veille.socket' => null]);
        Mock::disableAll();

        $docker(true)->enable();
        expect($commands())->not->toContain('php artisan veille');
        // This application already sends to its own, whose socket stays after a stop.
        mkdir(storage_path('veille'), recursive: true);
        touch(new Installation()->pidFile());
        expect($commands())->toContain('php artisan veille');
    } finally {
        Mock::disableAll();
    }
});

it('never lets its own failure reach the application', function () {
    config(['veille.server_name' => 'test', 'app.key' => null]);
    app()->bind(Dispatcher::class, fn () => throw new LogicException('Broken'));

    new VeilleServiceProvider(app())->boot();
})->throwsNoExceptions();

it('never lets what it adds to "composer dev" break the commands of the application', function () {
    config(['veille.socket' => null]);
    $broken = new Mock('Veille\Installation', 'stream_socket_client', static fn () => throw new LogicException('Broken'));
    $broken->enable();
    try {
        new VeilleServiceProvider(app())->boot();
    } finally {
        $broken->disable();
    }
})->throwsNoExceptions();

it('never lets a failure during a request reach the application', function () {
    app()->instance('config', new class(config()->all()) extends Repository
    {
        /** @param  array<mixed>|string  $key */
        public function get($key, $default = null): mixed
        {
            return $key === 'veille.mask_messages' ? throw new Error('Broken') : parent::get($key, $default);
        }
    });
    Route::get('/', function () {
        report(new LogicException('Refused'));
        Log::error('Refused');

        return 'ok';
    });

    $this->get('/')->assertOk();
});

it('leaves the handler of Guzzle as it is when nothing is recorded', function () {
    app()->forgetInstance(EntryTracker::class);
    $handler = fn () => throw new LogicException('Not called');

    expect(GuzzleHandler::create([], fn (): Closure => $handler))->toBe($handler);
});

it('names the application that sends, and its server', function (?string $laravel, ?string $veille, string $expected) {
    config(['app.name' => $laravel, 'veille.app_name' => $veille, 'veille.server_name' => $veille]);
    new VeilleServiceProvider(app())->boot();
    Route::get('/', fn () => 'ok');

    $this->visit('/');

    expect($this->frames()->last()?->get('application', 'server'))->toBe([$expected, $veille === null || $veille === '' ? gethostname() : $veille]);
})->with([
    'as Laravel does' => ['Shop', null, 'Shop'],
    'as Veille must show it' => ['Shop', 'Shop (staging)', 'Shop (staging)'],
    // "VEILLE_APP_NAME=" in the .env file.
    'as Laravel does when its setting is empty' => ['Shop', '', 'Shop'],
    'without a name' => [null, null, ''],
]);
