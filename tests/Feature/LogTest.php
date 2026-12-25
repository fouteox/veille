<?php

declare(strict_types=1);

use Illuminate\Foundation\Auth\User;
use Illuminate\Foundation\Bootstrap\HandleExceptions;
use Illuminate\Log\Events\MessageLogged;
use Illuminate\Support\Facades\Event;
use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Route;
use Monolog\Handler\TestHandler;
use Psr\Log\LoggerInterface;
use Veille\Entries\Entry;
use Veille\Entries\EntryKind;
use Veille\Entries\Flag;
use Veille\Recorders\EntryTracker;

const ERROR = Flag::KEPT | Flag::EXCEPTION;
const LATER = ERROR | Flag::COUNTED;

beforeEach(fn () => config(['veille.sample_percent' => 0]));

function refund(): void
{
    Log::error('Refund refused for '.CANARY.'@example.test', ['customer' => CANARY]);
}

it('takes an error of the log for an error, once, without its context nor its values', function (Closure $action, array $expected) {
    Route::get('/log', function () use ($action) {
        $action();

        return 'ok';
    });

    $this->visit('/log');

    expect($this->frames()->entries()->rows('status', 'flags', 'exception_class', 'message'))->toBe($expected)
        ->and($this->veille->bytes())->not->toContain(CANARY)->not->toContain('example');
})->with([
    'warning' => [fn () => Log::warning('Low stock for '.CANARY), [[200, 0, '', '']]],
    'error' => [refund(...), [[200, ERROR, 'Log::error', 'Refund refused for [email]']]],
    'critical' => [fn () => Log::critical('Disk full'), [[200, ERROR, 'Log::critical', 'Disk full']]],
    // Laravel accepts it.
    'in capitals' => [fn () => Log::log('ERROR', 'Disk full'), [[200, ERROR, 'Log::error', 'Disk full']]],
    'only the first of a loop' => [function (): void {
        foreach (['emergency', 'error', 'alert'] as $level) {
            Log::log($level, "Failure $level");
        }
    }, [[200, ERROR, 'Log::emergency', 'Failure emergency']]],
    // Laravel also logs the exception that is reported.
    'reported' => [fn () => report(new LogicException('Order unavailable')), [[200, ERROR, 'LogicException', 'Order unavailable']]],
    'exception in the context' => [
        fn () => Log::error('Refusal of '.CANARY, ['order' => 7, 'exception' => new TypeError('Refused')]),
        [[200, ERROR, 'TypeError', 'Refused']],
    ],
    // The same error, logged then thrown, or the opposite.
    'logged, then thrown' => [function (): void {
        refund();
        throw new DomainException('Refused');
    }, [[500, ERROR, 'DomainException', 'Refused']]],
    'reported, then logged' => [function (): void {
        report(new DomainException('Refused'));
        refund();
    }, [[200, ERROR, 'DomainException', 'Refused']]],
    'after the response' => [fn () => defer(refund(...)), [[200, 0, '', ''], [Entry::ERROR_ONLY, LATER, 'Log::error', 'Refund refused for [email]']]],
    // Laravel says it in its emergency log, between the report and the log.
    'missing channel' => [function (): void {
        config(['logging.default' => 'missing']);
        defer(fn () => report(new DomainException('Refused')));
        report(new LogicException('Order unavailable'));
    }, [
        [200, ERROR, 'LogicException', 'Order unavailable'],
        [Entry::ERROR_ONLY, LATER, 'InvalidArgumentException', 'Log [missing] is not defined.'],
        [Entry::ERROR_ONLY, LATER, 'DomainException', 'Refused'],
        [Entry::ERROR_ONLY, LATER, 'InvalidArgumentException', 'Log [missing] is not defined.'],
    ]],
]);

it('starts the stack of a logged error in the application', function (Closure $log) {
    $refund = function () use ($log): void {
        $log();
    };
    Route::get('/log', $refund);

    $this->visit('/log');

    [$place, $call] = explode("\n", $this->frames()->entries()->sole()->text('stack'));
    expect($place)->toMatch('~^tests/Feature/LogTest\.php:\d+$~')
        ->and($call)->toMatch('~^tests/Feature/LogTest\.php:\d+ \S*\{closure\}$~');
})->with([
    'facade' => [fn () => Log::error('Refused')],
    'channel' => [fn () => Log::channel('null')->error('Refused')],
    'helper' => [fn () => logger()->error('Refused')],
    'injected' => [fn () => app(LoggerInterface::class)->error('Refused')],
]);

it('sends what the application logged before an error', function (Closure $action, array $expected) {
    Route::get('/log', function () use ($action) {
        Log::channel('null')->info('Order received from '.CANARY.'@example.test', ['customer' => CANARY]);
        Log::log('WARNING', 'Stock is low, one left');
        $action();

        return 'ok';
    });

    $this->visit('/log');

    expect($this->frames()->details(EntryKind::Log)->rows('status', 'label'))->toBe($expected)
        ->and($this->veille->bytes())->not->toContain(CANARY);
})->with(function (): array {
    $before = [[200, 'Order received from [email]'], [300, 'Stock is low, one left']];
    $refuse = fn () => throw new LogicException('No stock');

    return [
        'nothing' => [fn () => null, []],
        'thrown' => [$refuse, $before],
        'logged' => [refund(...), $before],
        'without an exception' => [fn () => abort(503), $before],
        'after the response' => [fn () => defer($refuse), $before],
    ];
});

it('sends nothing that the application does not write to its log', function () {
    config(['logging.channels.quiet' => ['driver' => 'monolog', 'handler' => TestHandler::class, 'level' => 'info']]);
    Route::get('/log', function () {
        Log::channel('quiet')->debug('Hidden');
        Log::channel('quiet')->info('Written');
        throw new LogicException('No stock');
    });

    $this->visit('/log');

    expect($this->frames()->details(EntryKind::Log)->rows('label'))->toBe([['Written']]);
});

it('sends no deprecation, which would push out what the application logs', function (bool $trace) {
    config(['logging.deprecations' => ['channel' => 'null', 'trace' => $trace]]);
    putenv('LOG_DEPRECATIONS_WHILE_TESTING=true');
    Route::get('/log', function () {
        Log::warning('Stock is low, one left');
        for ($i = 0; $i < 20; $i++) {
            new HandleExceptions()->handleDeprecationError("Function $i() is deprecated", 'app/Stock.php', 1);
        }
        throw new LogicException('No stock');
    });
    $seen = 0;
    Event::listen(MessageLogged::class, function () use (&$seen) {
        $seen++;
    });

    try {
        $this->visit('/log');
    } finally {
        putenv('LOG_DEPRECATIONS_WHILE_TESTING');
    }

    expect($this->frames()->details(EntryKind::Log)->rows('label'))->toBe([['Stock is low, one left']])
        ->and($seen)->toBe(22);
})->with(['without their calls' => false, 'with their calls' => true]);

it('sends no line when messages are masked entirely', function () {
    config(['veille.mask_messages' => true, 'veille.logs' => true]);
    Route::get('/log', function () {
        Log::info('A customer called Martin');
        throw new LogicException('No stock');
    });

    $this->visit('/log');

    expect($this->frames()->details())->toBeEmpty();
});

it('sends every line of the log when asked, with its context', function (mixed $setting, array $expected) {
    config(['veille.logs' => $setting]);
    Route::get('/log', function () {
        Log::withContext(['tenant' => 12]);
        Log::info('Order 290255 received from '.CANARY.'@example.test', ['customer' => CANARY, 'by' => new User()->forceFill(['id' => 7])]);
        defer(fn () => Log::debug('Invoice printed'));

        return 'ok';
    });

    $this->visit('/log');
    app(EntryTracker::class)->processEnded();

    [$entry] = $this->frames()->entries();
    expect($this->frames()->of($entry)->rows('kind', 'status', 'label'))->toBe($expected)
        ->and($this->veille->bytes())->not->toContain(CANARY);
})->with([
    'by default' => [false, []],
    'on' => ['on', [
        [EntryKind::Line->value, 200, 'Order 290255 received from [email] tenant=12 customer=? by=User(7)'],
        [EntryKind::Line->value, 100, 'Invoice printed tenant=12'],
    ]],
]);

it('sends the lines before an error twice, for its issue and for the log', function () {
    config(['veille.logs' => true]);
    Route::get('/log', function () {
        Log::info('Order 290255 received');
        throw new LogicException('No stock');
    });

    $this->visit('/log');

    // The time tells that it is the same line.
    [[$timeUs]] = $this->frames()->details(EntryKind::Line)->rows('start_us');
    expect($this->frames()->details(EntryKind::Log)->rows('start_us', 'label'))->toBe([[$timeUs, 'Order ? received']])
        ->and($this->frames()->details(EntryKind::Line)->rows('label'))->toBe([['Order 290255 received'], ['No stock']]);
});

it('sends what is logged outside any entry at the end of the process', function () {
    config(['veille.logs' => true]);
    app(EntryTracker::class)->discard();
    Log::info('Worker started by '.base_path('artisan'));
    app(EntryTracker::class)->processEnded();

    expect($this->frames()->rows('kind', 'label'))->toBe([[EntryKind::Line->value, 'Worker started by artisan']]);
});

it('sends at once what a destructor logs when the process ends', function () {
    config(['veille.logs' => true]);
    $tracker = app(EntryTracker::class);
    $tracker->discard();
    $tracker->processEnding();
    $tracker->processEnded();
    Log::info('File closed');

    expect($this->frames()->rows('label'))->toBe([['File closed']]);
});
