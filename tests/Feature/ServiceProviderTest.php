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

// The tests cannot write to /run. PHP remembers the first function it finds: this one must exist before.
$docker = new Mock('Veille\Installation', 'stream_socket_client', static fn (string $address): mixed => str_ends_with($address, '/events.sock') ? fopen('php://memory', 'r') : false);
$docker->define();

it('publishes its settings', function () {
    expect(ServiceProvider::pathsToPublish(VeilleServiceProvider::class, 'veille-config'))->toHaveCount(1)
        ->each->toBe(config_path('veille.php'));
});

it('restarts with the application', function () {
    expect(ServiceProvider::$reloadCommands)->toContain('veille:restart');
});

it('starts Veille with "composer dev", unless Docker already runs one', function () use ($docker) {
    config(['veille.socket' => null]);
    $commands = function (): array {
        new ReflectionClass(DevCommands::class)->setStaticPropertyValue('commands', []);
        new VeilleServiceProvider(app())->boot();

        return array_column(DevCommands::commands(), 'command');
    };

    expect($commands())->toContain('php artisan veille');
    $docker->enable();
    try {
        expect($commands())->not->toContain('php artisan veille');
        // This application already sends to its own, whose socket stays after a stop.
        mkdir(storage_path('veille'), recursive: true);
        touch(new Installation()->pidFile());
        expect($commands())->toContain('php artisan veille');
    } finally {
        $docker->disable();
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

it('names the application that sends', function (?string $laravel, ?string $veille, string $expected) {
    config(['app.name' => $laravel, 'veille.app_name' => $veille]);
    new VeilleServiceProvider(app())->boot();
    Route::get('/', fn () => 'ok');

    $this->visit('/');

    expect($this->frames()->last()?->text('application'))->toBe($expected);
})->with([
    'as Laravel does' => ['Shop', null, 'Shop'],
    'as Veille must show it' => ['Shop', 'Shop (staging)', 'Shop (staging)'],
    'without a name' => [null, null, ''],
]);
