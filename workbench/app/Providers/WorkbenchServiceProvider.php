<?php

declare(strict_types=1);

namespace Workbench\App\Providers;

use GuzzleHttp\Utils;
use Illuminate\Contracts\Debug\ExceptionHandler;
use Illuminate\Foundation\Exceptions\Handler;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Event;
use Illuminate\Support\ServiceProvider;
use Symfony\Component\ErrorHandler\Error\FatalError;
use Veille\GuzzleHandler;
use Workbench\App\Events\OrderPlaced;
use Workbench\App\Listeners\SendReceipt;
use Workbench\App\Support\Database;
use Workbench\App\Support\Memory;

final class WorkbenchServiceProvider extends ServiceProvider
{
    public function register(): void
    {
        config([
            // Horizon waits for one minute before it restarts the same dead worker twice: there must be enough of them.
            'horizon.defaults.supervisor-1' => [
                'connection' => 'redis', 'queue' => ['default', 'client-1234567'], 'balance' => false,
                'maxProcesses' => 12, 'memory' => 128, 'tries' => 1, 'timeout' => 20, 'sleep' => 0.1,
            ],
            'horizon.environments' => ['*' => ['supervisor-1' => []]],
        ]);
        // Reporting a fatal error also takes memory in the application: files to compile without OPcache, a
        // detailed error page. Veille must leave enough of it.
        $this->callAfterResolving(ExceptionHandler::class, static function (ExceptionHandler $handler): void {
            if ($handler instanceof Handler) {
                $handler->reportable(static fn (FatalError $error) => Memory::borrow(12 << 20));
            }
        });
    }

    public function boot(): void
    {
        Event::listen(OrderPlaced::class, SendReceipt::class);
        Utils::setDefaultHandlerFactory(GuzzleHandler::create(...));
        if (Request::capture()->is('shops/*')) {
            // Like an application that looks for its customer in the address, before any route.
            Database::read('id', 2);
        }
    }
}
