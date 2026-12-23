<?php

declare(strict_types=1);

use Veille\Entries\EntryKind;
use Veille\Entries\Flag;
use Veille\Tests\Support\Application;

beforeEach(function () {
    $this->application = new Application;
});

afterEach(function () {
    expect($this->application->veille->bytes())->not->toContain(CANARY);
    $this->application->stop();
});

it('sends the command of a process, with its real result', function (string $end, int $status, string $class, int $queries) {
    $this->application->artisan('report', $end, '--token='.CANARY)->run();

    [$entry] = $this->application->settle()->entries();

    expect($entry->get('kind', 'label', 'status', 'exception_class', 'query_count'))
        ->toBe([EntryKind::Command->value, 'artisan report', $status, $class, $queries])
        ->and($entry->has(Flag::COUNTED))->toBeFalse();
})->with([
    'success' => ['success', 200, '', 2],
    'failure' => ['failure', 500, '', 2],
    'exception' => ['exception', 500, 'LogicException', 2],
    'exit()' => ['exit', 500, '', 2],
    'memory' => ['memory', 500, 'Symfony\Component\ErrorHandler\Error\FatalError', 2],
    'work after its end' => ['afterwards', 200, '', 4],
]);

it('counts in the command those it calls and the requests it simulates, but not its jobs', function () {
    $this->application->artisan('report', 'calls')->mustRun();

    [$job, $command] = $entries = $this->application->settle()->entries();

    expect($entries)->toHaveCount(2)
        ->and($job->get('kind', 'label'))->toBe([EntryKind::Job->value, 'Workbench\App\Jobs\Silent'])
        ->and($command->get('kind', 'label', 'status', 'query_count'))->toBe([EntryKind::Command->value, 'artisan report', 200, 6])
        ->and($job->id('trace_id'))->toBe($command->id('trace_id'));
});

it('sends a command of the application whose name is close to those of Laravel', function () {
    $this->application->artisan('migrate:customers')->mustRun();

    [$entry] = $this->application->settle()->entries();

    expect($entry->get('label', 'status', 'query_count'))->toBe(['artisan migrate:customers', 200, 2]);
});

it('sends a deployment command only when it fails', function () {
    foreach ([['migrate', '--force'], ['config:clear'], ['cache:clear', 'missing']] as $arguments) {
        $this->application->artisan(...$arguments)->run();
    }

    $entries = $this->application->settle()->entries();

    expect($entries)->toHaveCount(1)
        ->and($entries[0]->get('label', 'status', 'exception_class'))->toBe(['artisan cache:clear', 500, 'InvalidArgumentException']);
});

it('sends neither an unknown command nor a worker', function (string ...$arguments) {
    $this->application->artisan(...$arguments)->run();

    expect($this->application->settle()->entries())->toBeEmpty();
})->with([
    'unknown' => ['missing:command'],
    'queue:work' => ['queue:work', 'database', '--stop-when-empty'],
    'a failed test' => ['test'],
    'a prompt' => ['db', 'missing'],
]);
