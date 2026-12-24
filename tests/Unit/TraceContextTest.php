<?php

declare(strict_types=1);

use Veille\Entries\TraceContext;

test('a context goes through a queue unchanged', function () {
    $context = new TraceContext(PHP_INT_MAX, 10, true, PHP_INT_MIN);
    expect(TraceContext::fromArray($context->toArray()))->toEqual($context);
});

test('an unreadable context starts another trace', function (mixed $values) {
    expect(TraceContext::fromArray($values))->toBeNull();
})->with(function () {
    $valid = new TraceContext(7, 10, true)->toArray();
    yield 'nothing' => [null];
    yield 'text' => ['7'];
    yield 'only a date' => [['queuedAt' => 1.5]];
    yield 'text as identifier' => [['id' => '7'] + $valid];
    yield 'no identifier' => [['id' => 0] + $valid];
    yield 'negative percentage' => [['samplePercent' => -1] + $valid];
    yield 'percentage too high' => [['samplePercent' => 101] + $valid];
    yield 'text as choice' => [['kept' => 'yes'] + $valid];
    yield 'text as user' => [['user' => 'bob'] + $valid];
});

// Random draws: the bounds are more than six standard deviations away.
test('the share of the traces that are kept is the one asked for', function (int $percent, int $least, int $most) {
    $kept = count(array_filter(range(1, 10_000), static fn (): bool => TraceContext::start($percent)->kept));
    expect($kept)->toBeGreaterThanOrEqual($least)->toBeLessThanOrEqual($most);
})->with([[0, 0, 0], [1, 40, 160], [10, 820, 1180], [100, 10_000, 10_000]]);
