<?php

declare(strict_types=1);

use Symfony\Component\Console\Command\Command;
use Symfony\Component\Console\ConsoleEvents;
use Symfony\Component\Console\Event\ConsoleCommandEvent;
use Symfony\Component\Console\Event\ConsoleErrorEvent;
use Symfony\Component\Console\Event\ConsoleTerminateEvent;
use Symfony\Component\Console\Input\ArrayInput;
use Symfony\Component\Console\Output\NullOutput;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Event\ExceptionEvent;
use Symfony\Component\HttpKernel\KernelEvents;
use Veille\Entries\EntryKind;
use Veille\Recorders\EntryTracker;
use Veille\Symfony\Recorders\CommandRecorder;
use Veille\Tests\Support\SymfonyApplication;

/** What PHP does when the process of a command ends. */
beforeEach(function () {
    $this->run = function (string $command): int {
        [$code] = $this->command($command);
        EntryTracker::endProcess();
        $this->tracker()->record(static fn (EntryTracker $tracker) => $tracker->processEnded());

        return $code;
    };
});

it('sends a command and its queries, from the start of its process', function () {
    $start = $_SERVER['REQUEST_TIME_FLOAT'];
    $_SERVER['REQUEST_TIME_FLOAT'] = microtime(true) - 5;
    $this->application()->work = static function (SymfonyApplication $app): void {
        $app->database->fetchOne('select 1');
    };

    expect(($this->run)('app:import'))->toBe(0)
        ->and($this->frames()->entries()->rows('kind', 'label', 'status', 'query_count'))->toBe([[EntryKind::Command->value, 'console app:import', 200, 1]])
        ->and($this->frames()->entries()->sole()->int('duration_us'))->toBeGreaterThan(4_000_000);
    $_SERVER['REQUEST_TIME_FLOAT'] = $start;
});

it('counts in a request the commands that it runs', function () {
    $this->application()->work = function (SymfonyApplication $app): void {
        $app->work = null;
        $this->command('cache:pool:list');
        $this->command('app:import');
    };

    $this->visit('/orders/42');

    expect($this->frames()->entries()->rows('label'))->toBe([['GET /orders/{id}']]);
});

it('sends a command that fails', function (Closure $work, string $class) {
    $this->application()->work = $work;

    expect(($this->run)('app:import'))->toBe(1)
        ->and($this->frames()->entries()->rows('label', 'status', 'exception_class'))->toBe([['console app:import', 500, $class]]);
})->with([
    'by its code' => [fn () => 1, ''],
    'by an exception' => [fn () => throw new LogicException, 'LogicException'],
]);

it('sends a command that prepares a deployment only when it fails', function () {
    ($this->run)('cache:pool:clear cache.app');
    expect($this->frames()->entries())->toBeEmpty();

    $this->start();
    ($this->run)('cache:pool:clear no-such-pool');
    expect($this->frames()->entries()->rows('label', 'status'))->toBe([['console cache:pool:clear', 500]]);
});

it('sends a command of the application whose name begins as those of Symfony', function () {
    $this->application()->work = static fn () => 0;

    ($this->run)('cache:refresh-prices');

    expect($this->frames()->entries()->rows('label', 'status'))->toBe([['console cache:refresh-prices', 200]]);
});

it('sends only the errors of a command that a signal stops', function (Closure $work, array $entries) {
    $command = new Command('app:watch');
    $input = new ArrayInput([]);
    $recorder = new CommandRecorder($this->tracker());

    $recorder->starting(new ConsoleCommandEvent($command, $input, new NullOutput));
    $this->tracker()->record($work);
    $recorder->finished(new ConsoleTerminateEvent($command, $input, new NullOutput, 143, 15));
    $this->tracker()->record(static fn (EntryTracker $tracker) => $tracker->processEnded());

    expect($this->frames()->entries()->rows('label', 'status', 'exception_class'))->toBe($entries);
})->with([
    'without any' => [static fn () => null, []],
    'with one' => [static fn (EntryTracker $tracker) => $tracker->report(new LogicException), [['console app:watch', 200, 'LogicException']]],
]);

it('sends the failure of a command that reaches its own time limit', function () {
    $command = new Command('app:import');
    $input = new ArrayInput([]);
    $recorder = new CommandRecorder($this->tracker());

    $recorder->starting(new ConsoleCommandEvent($command, $input, new NullOutput));
    $recorder->finished(new ConsoleTerminateEvent($command, $input, new NullOutput, 142, SIGALRM));
    $this->tracker()->record(static fn (EntryTracker $tracker) => $tracker->processEnded());

    expect($this->frames()->entries()->rows('label', 'status'))->toBe([['console app:import', 500]]);
});

it('leaves an error that the application forgives', function () {
    $this->application()->work = static fn () => throw new LogicException;
    $this->listen(ConsoleEvents::ERROR, static fn (ConsoleErrorEvent $event) => $event->setExitCode(0));

    ($this->run)('app:import');

    expect($this->frames()->entries()->rows('status', 'exception_class'))->toBe([[200, '']]);
});

it('goes on with a command after a page that fails', function () {
    $this->application()->work = function (SymfonyApplication $app): void {
        $app->work = static fn () => throw new LogicException;
        expect(fn () => $this->kernel->handle(Request::create('/orders/42'), catch: true))->toThrow(LogicException::class);
        $app->database->fetchOne('select 1');
    };
    // Nothing answers this exception.
    $this->listen(KernelEvents::EXCEPTION, static fn (ExceptionEvent $event) => $event->stopPropagation(), 64);

    ($this->run)('app:import');

    expect($this->frames()->entries()->rows('label', 'status', 'query_count'))->toBe([['console app:import', 200, 1]]);
});

it('leaves the commands of the developer and those of Veille, with the ones that they call', function (string $command) {
    $this->application()->work = static fn () => 1;
    ($this->run)($command);
    ($this->run)('app:import');

    expect($this->frames()->entries())->toBeEmpty();
})->with(['list', 'debug:router', 'about', 'veille:check']);

it('leaves a command that does not exist', function () {
    ($this->run)('no-such-command');

    expect($this->frames()->entries())->toBeEmpty();
});

it('counts in a command the commands and the pages that it asks for', function () {
    $this->application()->work = function (SymfonyApplication $app): void {
        $app->work = static function (SymfonyApplication $app): Response {
            $app->database->fetchOne('select 1');

            return new Response(status: 404);
        };
        $this->command('cache:refresh-prices');
        $request = Request::create('/orders/42');
        $this->kernel->terminate($request, $this->kernel->handle($request));
        $app->database->fetchOne('select 1');
    };

    ($this->run)('app:import');

    expect($this->frames()->entries()->rows('label', 'status', 'query_count'))->toBe([['console app:import', 200, 3]]);
});
