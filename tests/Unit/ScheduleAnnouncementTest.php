<?php

declare(strict_types=1);

use Veille\Entries\ScheduleAnnouncement;
use Veille\Tests\Support\Frame;

test('an announcement fits in one frame', function () {
    $announcement = new ScheduleAnnouncement;
    foreach (range(1, 100) as $n) {
        $announcement->add("$n ".str_repeat("é\n", $n === 1 ? 200 : 80), $n);
    }
    // Shorter than the room that is left.
    $announcement->add('short', 7);
    $bytes = $announcement->encode();
    expect(strlen($bytes))->toBeGreaterThan(16_000)->toBeLessThanOrEqual(16_386);
    $tasks = Frame::first($bytes)->tasks();
    expect(count($tasks))->toBeGreaterThan(60)->toBeLessThan(101);
    expect(strlen((string) array_key_first($tasks)))->toBeLessThanOrEqual(255)->toBeGreaterThan(250);
    expect($tasks['short'])->toBe(7);
});

// One byte more, and Veille would refuse them all.
test('an announcement leaves out the task that is one byte too long', function () {
    $announcement = new ScheduleAnnouncement;
    foreach ([...array_fill(0, 61, 255), 124, 124] as $bytes) {
        $announcement->add(str_repeat('a', $bytes), 7);
    }
    expect(Frame::all($announcement->encode()))->toHaveCount(1);
});

test('an announcement may have no task', function () {
    expect(Frame::first(new ScheduleAnnouncement()->encode())->tasks())->toBe([]);
});
