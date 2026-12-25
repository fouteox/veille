<?php

declare(strict_types=1);

use Illuminate\Auth\AuthenticationException;
use Illuminate\Auth\GenericUser;
use Illuminate\Console\Events\CommandFinished;
use Illuminate\Console\Events\CommandStarting;
use Illuminate\Contracts\Http\Kernel;
use Illuminate\Foundation\Auth\User;
use Illuminate\Foundation\Http\Middleware\PreventRequestsDuringMaintenance;
use Illuminate\Foundation\Http\Middleware\TrimStrings;
use Illuminate\Http\Client\ConnectionException;
use Illuminate\Http\Request;
use Illuminate\Routing\RouteCollection;
use Illuminate\Routing\Router;
use Illuminate\Support\Facades\Auth;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Route;
use Laravel\Octane\Events\RequestReceived;
use Laravel\Octane\Events\RequestTerminated;
use Laravel\Octane\Events\WorkerErrorOccurred;
use Symfony\Component\Console\Input\ArrayInput;
use Symfony\Component\Console\Output\NullOutput;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Exception\HttpException;
use Veille\Entries\Entry;
use Veille\Entries\EntryKind;
use Veille\Entries\Flag;
use Veille\Recorders\EntryTracker;
use Veille\Tests\Support\Frame;
use Veille\Tests\Support\Protocol;
use Veille\VeilleServiceProvider;
use Workbench\App\Jobs\Nested;

/** An error of the application that chooses the status of the response. */
final class Unavailable extends HttpException {}

function checkout(): never
{
    throw new RuntimeException('Payment failed: password='.CANARY);
}

function showOrder(): string
{
    DB::select('select "id", "name" from users where email = ? and name != \'Zq9canary\'', [CANARY]);
    dispatch_sync(new Nested);

    return 'ok';
}

/** Jobs that each run the next one, with a query each. */
function nest(int $jobs): void
{
    if ($jobs > 0) {
        dispatch(function () use ($jobs): void {
            DB::select('select 1');
            nest($jobs - 1);
        })->onConnection('sync');
    }
}

/** What "php artisan route:cache" does. */
function cacheRoutes(): void
{
    $routes = Route::getRoutes();
    if (! $routes instanceof RouteCollection) {
        throw new LogicException('Already cached');
    }
    foreach ($routes->getRoutes() as $route) {
        $route->prepareForSerialization();
    }
    Route::setCompiledRoutes($routes->compile());
}

it('sends a request, its queries and its jobs, without any private value', function (int $samplePercent) {
    config(['veille.sample_percent' => $samplePercent]);
    Route::get('/orders/{id}', fn (string $id) => showOrder());

    $this->visit('/orders/'.CANARY.'?token='.CANARY, [
        'HTTP_AUTHORIZATION' => 'Bearer '.CANARY,
        'HTTP_COOKIE' => 'auth='.CANARY,
    ])->assertOk();

    $frames = $this->frames();
    [$job, $order] = $frames->entries();
    expect($job->get('kind', 'label', 'query_count', 'repeat_max', 'sample_percent'))->toBe([EntryKind::Job->value, Nested::class, 1, 1, $samplePercent])
        ->and($order->get('kind', 'label', 'query_count', 'repeat_max', 'sample_percent'))->toBe([EntryKind::Request->value, 'GET /orders/{id}', 1, 1, $samplePercent])
        ->and($job->id('trace_id'))->toBe($order->id('trace_id'))
        ->and($order->int('query_us'))->toBeGreaterThan(0);
    // The counts stay exact without the details.
    expect($frames->details())->toHaveCount($samplePercent === 0 ? 0 : 2);
    foreach ($frames->details() as $query) {
        $entry = $query->id('entry_id') === $order->id('entry_id') ? $order : $job;
        expect([$query->id('trace_id'), $query->id('key')])->toBe([$entry->id('trace_id'), $entry->id('repeat_key')])
            ->and($query->int('start_us'))->toBeBetween($entry->int('start_us'), $entry->int('start_us') + $entry->int('duration_us'));
    }
    if ($samplePercent === 100) {
        expect(array_values($frames->labels()))->toContain('select "id", "name" from users where email = ? and name != ?');
    }
    foreach ([CANARY, 'Authorization', 'Bearer', 'Cookie', 'token=', base_path()] as $private) {
        expect($this->veille->bytes())->not->toContain($private);
    }
})->with([100, 0]);

it('tells users apart, without a number that another application could guess', function () {
    Route::get('/me', fn () => 'ok');
    config(['app.key' => 'that of this application']);
    $this->visit('/me');
    foreach ([new GenericUser(['id' => 1]), new GenericUser(['id' => 1]), new GenericUser(['id' => 2]), new User()->forceFill(['id' => 1])] as $user) {
        $this->actingAs($user)->visit('/me');
    }
    foreach (['that of another application', ''] as $key) {
        config(['app.key' => $key]);
        $this->visit('/me');
    }

    [$guest, $first, $same, $second, $otherModel, $otherKey, $noKey] = $this->frames()->entries()->toBase()->map(fn (Frame $entry): string => $entry->id('user'))->all();
    expect($guest)->toBe('0')
        ->and($noKey)->toBe('0')
        ->and($same)->toBe($first)
        ->and(array_unique([$guest, $first, $second, $otherModel, $otherKey]))->toHaveCount(5);
});

it('keeps the user of a request for what follows it', function () {
    config(['app.key' => 'that of this application']);
    Route::get('/bye', function () {
        defer(function () {
            Auth::forgetUser();
            report(new DomainException('Refused'));
        });

        return 'ok';
    });

    $this->actingAs(new GenericUser(['id' => 1]))->visit('/bye');

    [$request, $error] = $this->frames()->entries();
    expect($error->id('user'))->toBe($request->id('user'))->not->toBe('0');
});

it('does not look for a user that the application has not read', function () {
    config(['app.key' => 'that of this application', 'auth.providers.users' => ['driver' => 'database', 'table' => 'users']]);
    DB::table('users')->insert(['id' => 1, 'name' => 'a', 'email' => 'b']);
    Route::get('/', fn () => 'ok');

    $this->withSession([Auth::getName() => 1])->visit('/');

    expect($this->frames()->entries()->sole()->get('query_count', 'user'))->toBe([0, 0]);
});

it('leaves to the application the failure of an outgoing request', function () {
    // Nothing listens there.
    Route::get('/', fn () => Http::get('http://127.0.0.1:1'));

    $this->visit('/')->assertServerError();

    expect($this->frames()->entries()->rows('exception_class'))->toBe([[ConnectionException::class]])
        ->and($this->frames()->details()->rows('label', 'status'))->toBe([['127.0.0.1:1', Entry::NO_RESPONSE]]);
});

it('names each method that Laravel can route, and the server', function () {
    foreach (Router::$verbs as $method) {
        Route::match([$method], '/search', fn () => 'ok');
        $this->call($method, '/search')->assertOk();
        app(EntryTracker::class)->closeFollowUp();
    }

    expect($this->frames()->entries()->rows('label', 'server'))
        ->toBe(array_map(fn (string $method): array => ["$method /search", gethostname()], Router::$verbs));
});

it('does not take the maintenance page for an outage', function (array $options, int $status) {
    config(['app.maintenance.driver' => 'array']);
    app()->maintenanceMode()->activate($options);

    // With PHP-FPM and Octane, its entry is open before Laravel answers.
    event(new RequestReceived(app(), app(), Request::create('/orders')));
    $this->get('/orders')->assertStatus($status);
    $this->get('/orders')->assertStatus($status);

    expect($this->frames()->entries()->rows('label'))->toBe([]);
})->with([
    'by default' => [[], 503],
    'with a status' => [['status' => 500], 500],
    'with a redirection' => [['redirect' => '/soon'], 302],
]);

it('sends a request whose response fails on its way, with Octane', function () {
    Route::get('/export', function () {
        DB::select('select 1');

        return response('ok', 202);
    });
    $request = Request::create('/export');

    event(new RequestReceived(app(), app(), $request));
    app(Kernel::class)->handle($request);
    event(new WorkerErrorOccurred(new RuntimeException('Broken stream'), app()));
    event(new RequestReceived(app(), app(), $request));

    expect($this->frames()->entries()->rows('label', 'status', 'query_count', 'message'))->toBe([['GET /export', 500, 1, 'Broken stream']])
        ->and(app(EntryTracker::class)->status)->toBe(200);
});

it('sends once, without waiting for the next request, an error that follows the response, with Octane', function (Closure $end, string $class) {
    Route::get('/export', fn () => 'ok');
    $request = Request::create('/export');

    event(new RequestReceived(app(), app(), $request));
    $response = app(Kernel::class)->handle($request);
    app(Kernel::class)->terminate($request, $response);
    $end($request, $response);

    expect($this->frames()->entries()->rows('label', 'status', 'exception_class'))
        ->toBe([['GET /export', 200, ''], ['GET /export', Entry::ERROR_ONLY, $class]]);
})->with([
    'logged' => [function (Request $request, Response $response): void {
        Log::error('Refused');
        event(new RequestTerminated(app(), app(), $request, $response));
    }, 'Log::error'],
    'thrown' => [fn () => event(new WorkerErrorOccurred(new DomainException('Refused'), app())), DomainException::class],
]);

it('still records a middleware that fails for those who go through the maintenance', function () {
    config(['app.maintenance.driver' => 'array']);
    app()->maintenanceMode()->activate([]);
    PreventRequestsDuringMaintenance::except('webhook');
    app()->instance(TrimStrings::class, new class
    {
        public function handle(): never
        {
            throw new DomainException('Refused');
        }
    });

    event(new RequestReceived(app(), app(), Request::create('/webhook')));
    $this->visit('/webhook')->assertStatus(500);
    PreventRequestsDuringMaintenance::flushState();

    expect($this->frames()->entries()->rows('status', 'exception_class'))->toBe([[500, DomainException::class]]);
});

it('still records what fails or runs behind the maintenance page', function () {
    config(['app.maintenance.driver' => 'array']);
    app()->maintenanceMode()->activate(['secret' => 'staff', 'except' => ['webhook']]);
    PreventRequestsDuringMaintenance::except('webhook');
    Route::get('/webhook', fn () => abort(503));
    $this->visit('/webhook');
    PreventRequestsDuringMaintenance::flushState();

    // A command that warms the cache up asks for a page before the end of the maintenance.
    $command = new ArrayInput([]);
    $_SERVER['REQUEST_TIME_FLOAT'] = microtime(true) - 5;
    event(new CommandStarting('cache:warm', $command, new NullOutput));
    $this->get('/orders')->assertStatus(503);
    event(new CommandFinished('cache:warm', $command, new NullOutput, 0));
    app(EntryTracker::class)->processEnded();

    [, $command] = $entries = $this->frames()->entries();
    expect($entries->rows('label', 'status'))->toBe([['GET /webhook', 503], ['artisan cache:warm', 200]])
        // The command also counts the time that Laravel took to start.
        ->and($command->int('duration_us'))->toBeBetween(5_000_000, 10_000_000);
});

it('keeps the trace of an error, with its place in the application', function () {
    config(['veille.sample_percent' => 0]);
    Route::get('/payments', function () {
        DB::select('select 1');
        checkout();
    });

    $this->visit('/payments')->assertServerError();

    $frames = $this->frames();
    $error = $frames->entries()->sole();
    $stack = explode("\n", $error->text('stack'));
    expect($error->get('status', 'sample_percent', 'flags', 'exception_class', 'message'))
        ->toBe([500, 100, Flag::KEPT | Flag::EXCEPTION, 'RuntimeException', 'Payment failed: password=?'])
        ->and($frames->details())->toHaveCount(1)
        ->and($stack[0])->toStartWith('tests/Feature/RequestTest.php:')
        ->and($stack[1])->toEndWith(' checkout')
        ->and($error->text('stack'))->toContain("\nvendor/laravel/framework/")->not->toContain(base_path());
});

it('tells the errors of the application from the refusals of a request', function (string $route, Closure $action, int $status, int $flags) {
    config(['veille.sample_percent' => 0]);
    Route::get($route, $action);

    $this->visit('/refusals')->assertStatus($status);

    expect($this->frames()->entries()->rows('label', 'status', 'flags'))
        ->toBe([[$status === 404 && $route !== '/refusals' ? Protocol::read()->labels['unmatched_route'] : 'GET /refusals', $status, $flags]]);
})->with([
    'no route' => ['/other', fn () => 'ok', 404, 0],
    'not found' => ['/refusals', fn () => abort(404), 404, 0],
    'invalid' => ['/refusals', fn () => validator([], ['a' => 'required'])->validate(), 422, 0],
    'guest' => ['/refusals', fn () => throw new AuthenticationException, 401, 0],
    // Laravel does not report it.
    'failure' => ['/refusals', fn () => abort(500), 500, Flag::KEPT | Flag::EXCEPTION],
    'reported' => ['/refusals', function () {
        report(new LogicException('Order unavailable'));

        return 'ok';
    }, 200, Flag::KEPT | Flag::EXCEPTION],
]);

it('keeps the class of an error that comes while Laravel starts', function (Exception $error) {
    config(['app.debug' => false]);
    app()->rebinding('request', fn () => throw $error);

    $this->visit('/', ['HTTP_ACCEPT' => 'text/html'])->assertServerError();

    expect($this->frames()->entries()->rows('status', 'exception_class', 'message'))
        ->toBe([[500, $error::class, 'Provider unavailable']]);
})->with([
    'any error' => new DomainException('Provider unavailable'),
    'one that has a status and a cause' => new Unavailable(500, 'Provider unavailable', new DomainException('Provider unavailable')),
]);

it('sends once a query that the database refuses, with the cause of the error', function () {
    config(['veille.sample_percent' => 0]);
    Route::get('/refused', function () {
        try {
            DB::select('select * from missing where email = ?', [CANARY]);
        } catch (Throwable $error) {
            report($error);
            throw new LogicException('Page unavailable', 0, $error);
        }
    });

    $this->visit('/refused')->assertServerError();

    $frames = $this->frames();
    $entry = $frames->entries()->sole();
    expect($entry->get('query_count', 'exception_class'))->toBe([1, 'LogicException'])
        ->and($entry->text('stack'))->toMatch('~^caused by: Illuminate\\\\Database\\\\QueryException vendor/laravel/~m')
        ->and($frames->details(EntryKind::Query)->rows('label', 'status'))->toBe([['select * from missing where email = ?', 500]])
        ->and($this->veille->bytes())->not->toContain(CANARY);
});

it('reads a refused query in the dialect of its connection', function (bool $isOnDemand) {
    config(['database.connections.address' => ['driver' => 'pgsql', 'url' => 'sqlite:///:memory:']]);
    Route::get('/refused', function () use ($isOnDemand) {
        $connection = $isOnDemand ? DB::build(['driver' => 'sqlite', 'database' => ':memory:']) : DB::connection('address');
        $connection->select('select * from "missing" where "name" = "'.CANARY.'"');
    });

    $this->visit('/refused')->assertServerError();

    expect($this->frames()->details()->rows('label', 'status'))->toBe([['select * from "missing" where "name" = ?', 500]]);
})->with(['created on demand' => true, 'driver given by its address' => false]);

it('masks the values that Laravel copies when a query is not even sent', function () {
    // An array among the values: PHP fails before the database.
    Route::get('/wrapped', fn () => DB::insert('insert into users (name, email) values (?, ?)', [CANARY, ['a']]));

    $this->visit('/wrapped')->assertServerError();

    expect($this->frames()->entries()->rows('message', 'flags'))->toBe([['Array to string conversion', Flag::KEPT | Flag::EXCEPTION]])
        ->and($this->veille->bytes())->not->toContain(CANARY);
});

it('never sends the source code of a cached closure', function (Closure $action, array $expected) {
    Route::get('/cached', $action);
    cacheRoutes();

    $this->visit('/cached')->assertServerError();

    $entries = $this->frames()->entries();
    expect($entries->rows('label', 'exception_class'))->toBe($expected)
        ->and($entries->every(fn ($entry): bool => str_contains(explode("\n", $entry->text('stack'))[0], '[closure]:')))->toBeTrue();
    foreach ([CANARY, 'contact', 'example'] as $code) {
        expect($this->veille->bytes())->not->toContain($code);
    }
})->with([
    'route' => [function () {
        $contact = 'Zq9canary@example.test';
        throw new DomainException('Refused', strlen($contact));
    }, [['GET /cached', 'DomainException']]],
    'type error' => [function () {
        $contact = 'Zq9canary@example.test';

        return new ReflectionFunction(fn (int $number): int => $number)->invoke($contact);
    }, [['GET /cached', 'TypeError']]],
    'job' => [function () {
        dispatch(function () {
            $contact = 'Zq9canary@example.test';
            throw new LogicException('Not sent', strlen($contact));
        })->onConnection('sync');
    }, [['Illuminate\Queue\CallQueuedClosure', 'LogicException'], ['GET /cached', 'LogicException']]],
]);

it('sends nothing without the socket of Veille', function (mixed $socket) {
    config(['veille.socket' => $socket]);
    app()->forgetInstance(EntryTracker::class);
    new VeilleServiceProvider(app())->boot();

    expect(app()->bound(EntryTracker::class))->toBeFalse();
})->with(['empty' => '', 'relative' => 'veille/events.sock', 'unreadable' => [['a']]]);

it('never turns the sampling setting into zero', function (mixed $setting, int $percent) {
    config(['veille.sample_percent' => $setting]);
    Route::get('/', fn () => 'ok');

    $this->visit('/');

    expect($this->frames()->entries()->rows('sample_percent'))->toBe([[$percent]]);
})->with([['abc', 100], ['', 100], ['250', 100], ['0.4', 1], ['20', 20], ['-1', 0], ['0', 0]]);

it('counts in the last job those that are nested too deep', function () {
    Route::get('/nested', function () {
        nest(20);

        return 'ok';
    });

    $this->visit('/nested');

    $entries = $this->frames()->entries();
    expect($entries->rows('kind', 'query_count'))->toBe([
        [EntryKind::Job->value, 5],
        ...array_fill(0, 15, [EntryKind::Job->value, 1]),
        [EntryKind::Request->value, 0],
    ]);
});
