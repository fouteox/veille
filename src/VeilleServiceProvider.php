<?php

declare(strict_types=1);

namespace Veille;

use Illuminate\Contracts\Debug\ExceptionHandler;
use Illuminate\Contracts\Events\Dispatcher;
use Illuminate\Foundation\DevCommands;
use Illuminate\Http\Client\Factory as Http;
use Illuminate\Http\Request;
use Illuminate\Support\ServiceProvider;
use Veille\Entries\ApplicationName;
use Veille\Entries\Origin;
use Veille\Installation\Binary;
use Veille\Installation\Installation;
use Veille\Laravel\DownloadClient;
use Veille\Laravel\Recorders\CommandRecorder;
use Veille\Laravel\Recorders\CurrentUser;
use Veille\Laravel\Recorders\ExceptionRecorder;
use Veille\Laravel\Recorders\JobRecorder;
use Veille\Laravel\Recorders\QueryRecorder;
use Veille\Laravel\Recorders\RequestRecorder;
use Veille\Laravel\Recorders\SafeDispatcher;
use Veille\Laravel\Recorders\ScheduleRecorder;
use Veille\Recorders\EntryTracker;
use Veille\Recorders\OutgoingRequestRecorder;

final class VeilleServiceProvider extends ServiceProvider
{
    private const string CONFIG = __DIR__.'/../config/veille.php';

    public function register(): void
    {
        // In depth: an application that published its file still receives the "settings" of the next versions.
        $this->replaceConfigRecursivelyFrom(self::CONFIG, 'veille');
    }

    public function boot(): void
    {
        if ($this->app->runningInConsole()) {
            $this->bootConsole();
        }
        // A failure of Veille never reaches the application.
        rescue($this->record(...), report: false);
    }

    private function bootConsole(): void
    {
        $this->app->bind(Installation::class, fn (): Installation => $this->installation());
        $this->app->bind(Binary::class, function (): Binary {
            $path = config('veille.binary');
            // Each command asks whether the binary is available: the client is not created for nothing.

            return new Binary($this->installation(), is_string($path) && $path !== '' ? $path : null, fn (string $url): string => $this->app->make(DownloadClient::class)->download($url));
        });
        $this->publishes([self::CONFIG => config_path('veille.php')], 'veille-config');
        $this->commands([
            Laravel\Console\StartCommand::class,
            Laravel\Console\UrlCommand::class,
            Laravel\Console\TestAlertsCommand::class,
            Laravel\Console\RelayEnvCommand::class,
            Laravel\Console\McpCommand::class,
            Laravel\Console\CheckCommand::class,
            Laravel\Console\RestartCommand::class,
        ]);
        $this->reloads('veille:restart');
        // Without it, "composer dev" does not start Veille. With an exception, no command of the application would run.
        rescue($this->startWithTheRest(...), report: false);
    }

    /** "composer dev" starts Veille too, unless something else already runs it. */
    private function startWithTheRest(): void
    {
        if (config('veille.socket') === null && $this->app->make(Binary::class)->isAvailable() && ! $this->installation()->isRunning()) {
            DevCommands::artisan('veille');
        }
    }

    private function installation(): Installation
    {
        return new Installation(storage_path('veille'), config('veille.socket'), $this->app->runningUnitTests(), 'php artisan', 'Remove this line from .env, then run php artisan config:clear.');
    }

    private function record(): void
    {
        $installation = $this->installation();
        if ($installation->whyDisabled() !== null) {
            return;
        }
        $transport = new Transport(
            $installation->socket(),
            filter_var(config('veille.fpm_persistent'), FILTER_VALIDATE_BOOL),
            $installation->configured === null ? $installation->localSocket() : null,
            ApplicationName::encode(self::firstFilled(config('veille.app_name'), config('app.name'))),
        );
        $origin = new Origin(
            self::firstFilled(config('veille.server_name'), gethostname()),
            self::firstFilled(config('veille.release')),
            $this->app->basePath(),
        );
        $tracker = new EntryTracker($transport, $origin, static fn (): array => (array) config('veille'), CurrentUser::fingerprint(...));
        $this->app->instance(EntryTracker::class, $tracker);

        $events = new SafeDispatcher($this->app->make(Dispatcher::class));
        $requests = new RequestRecorder($tracker);
        $requests->register($events);
        if ($this->app->runningInConsole()) {
            new CommandRecorder($tracker)->register($events);
        } elseif (! isset($_SERVER['LARAVEL_OCTANE'])) {
            // A worker of Octane boots before its first request, which it announces.
            $requests->received($this->app->make(Request::class));
        }
        new JobRecorder($tracker, $this->app)->register($events);
        new ScheduleRecorder($tracker, $this->app, $transport)->register($events);
        new QueryRecorder($tracker)->register($events);
        $exceptions = new ExceptionRecorder($tracker);
        $exceptions->register($events);
        // An application without errors or outgoing requests does not need these: they are not created for nothing.
        $this->callAfterResolving(ExceptionHandler::class, $exceptions->follow(...));
        $this->callAfterResolving(Http::class, fn (Http $http) => $http->globalMiddleware(new OutgoingRequestRecorder($tracker)));
        register_shutdown_function(static fn () => rescue($tracker->processEnded(...), report: false));
    }

    /** The first of these values that says something: Laravel reads "NAME=" of an .env file as an empty text. */
    private static function firstFilled(mixed ...$values): string
    {
        foreach ($values as $value) {
            if (is_scalar($value) && (string) $value !== '') {
                return (string) $value;
            }
        }

        return '';
    }
}
