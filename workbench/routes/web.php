<?php

declare(strict_types=1);

use Illuminate\Auth\GenericUser;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Auth;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Notification;
use Illuminate\Support\Facades\Route;
use Workbench\App\Events\OrderPlaced;
use Workbench\App\Jobs\FailsAfterResponse;
use Workbench\App\Jobs\Silent;
use Workbench\App\Notifications\InvoiceReady;
use Workbench\App\Support\Canary;
use Workbench\App\Support\Database;
use Workbench\App\Support\Memory;

Route::get('/', fn () => 'ok');
Route::view('/names', 'names');
Route::get('/fail', fn () => throw new RuntimeException('Failure for '.Canary::VALUE));
Route::match(['PROPFIND'], '/folder', fn () => 'ok')->withoutMiddleware('web');

// A route called by the application is not one more request.
Route::get('/inner', function () {
    Database::read('id', 1);

    return 'ok';
});
Route::get('/outer', function () {
    Database::read('name', 1);
    Route::dispatch(Request::create('/inner'));
    Database::read('name', 1);

    return 'ok';
});

Route::get('/dispatch/{job}', function (string $job) {
    if ($job === 'Later') {
        // Signed in, with a name that must stay here.
        Auth::setUser(new GenericUser(['id' => 4242, 'name' => Canary::VALUE]));
    }
    match ($job) {
        // Held by Laravel until the end of the transaction.
        'Closure' => DB::transaction(static function (): void {
            dispatch(static function (): void {})->afterCommit();
        }),
        'SendReceipt' => event(new OrderPlaced),
        'InvoiceReady' => Notification::route('mail', 'client@example.test')->notify(new InvoiceReady),
        'Later' => dispatch(new Silent)->onQueue('client-1234567')->delay(2),
        default => dispatch(app('Workbench\App\Jobs\\'.$job)),
    };

    return 'ok';
});

// What Laravel runs once the response is gone may fail too.
Route::get('/after/{how}', function (string $how) {
    match ($how) {
        'defer' => defer(function (): void {
            Database::read('id', 1);
            throw new DomainException('Refused');
        }),
        'inner' => defer(function (): void {
            Route::dispatch(Request::create('/inner'));
            throw new DomainException('Refused for '.Canary::VALUE);
        }),
        'terminating' => app()->terminating(fn () => throw new DomainException('Refused')),
        'job' => FailsAfterResponse::dispatchAfterResponse(),
        // A loop on customers, all of them failing.
        'loop' => defer(function (): void {
            for ($i = 0; $i < 30; $i++) {
                report(new DomainException('Refused'));
            }
        }),
        'log' => defer(function (): void {
            Log::error('Refused');
            Log::error('Refused again');
        }),
        'memory' => defer(fn () => Memory::exhaust()),
        default => defer(fn () => Database::read('id', 1)),
    };

    return 'ok';
});

// Once the start of the response is gone, Laravel can no longer show its error page.
Route::get('/stream/{how}', fn (string $how) => response()->stream(function () use ($how): void {
    echo 'ok';
    ob_flush();
    flush();
    if ($how === 'memory') {
        Memory::exhaust();
    }
    throw new DomainException('Refused');
}));

// A request may die like a job.
Route::get('/die/{how}', function (string $how) {
    Database::read('id', 1);
    if ($how === 'exit') {
        exit('done');
    }
    Memory::exhaust();
});
