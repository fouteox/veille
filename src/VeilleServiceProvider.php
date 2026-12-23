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
use Veille\Recorders\CommandRecorder;
use Veille\Recorders\EntryTracker;
use Veille\Recorders\ExceptionRecorder;
use Veille\Recorders\JobRecorder;
use Veille\Recorders\OutgoingRequestRecorder;
use Veille\Recorders\QueryRecorder;
use Veille\Recorders\RequestRecorder;
use Veille\Recorders\SafeDispatcher;
use Veille\Recorders\ScheduleRecorder;
use Veille\Recorders\UserFingerprint;

final class VeilleServiceProvider extends ServiceProvider
{
    private const string CONFIG = __DIR__.'/../config/veille.php';

    public function register(): void
    {
        $this->mergeConfigFrom(self::CONFIG, 'veille');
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
        $this->publishes([self::CONFIG => config_path('veille.php')], 'veille-config');
        $this->commands([
            Console\StartCommand::class,
            Console\UrlCommand::class,
            Console\TestAlertsCommand::class,
            Console\RelayEnvCommand::class,
            Console\McpCommand::class,
            Console\CheckCommand::class,
            Console\RestartCommand::class,
        ]);
        $this->reloads('veille:restart');
        // Without it, "composer dev" does not start Veille. With an exception, no command of the application would run.
        rescue($this->startWithTheRest(...), report: false);
    }

    /** "composer dev" starts Veille too, unless something else already runs it. */
    private function startWithTheRest(): void
    {
        if (config('veille.socket') === null && Binary::isAvailable() && ! new Installation()->isShared()) {
            DevCommands::artisan('veille');
        }
    }

    private function record(): void
    {
        $installation = new Installation;
        if ($installation->whyDisabled() !== null) {
            return;
        }
        $name = config('veille.app_name') ?? config('app.name');
        $transport = new Transport(
            $installation->socket(),
            filter_var(config('veille.fpm_persistent'), FILTER_VALIDATE_BOOL),
            $installation->configured === null ? $installation->localSocket() : null,
            ApplicationName::encode(is_scalar($name) ? (string) $name : ''),
        );
        $server = config('veille.server_name') ?? gethostname();
        $release = config('veille.release');
        $origin = new Origin(
            is_scalar($server) ? (string) $server : '',
            is_scalar($release) ? (string) $release : '',
            $this->app->basePath(),
        );
        $tracker = new EntryTracker($transport, $origin, new UserFingerprint);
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
}
