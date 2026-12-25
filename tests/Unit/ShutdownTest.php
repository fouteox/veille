<?php

declare(strict_types=1);

use Symfony\Component\Process\PhpExecutableFinder;
use Symfony\Component\Process\Process;

test('Veille still runs when no memory page is left', function (int $draw) {
    $php = (string) new PhpExecutableFinder()->find();
    // PHP 8.4 ignores the last of these settings.
    $process = new Process([$php, '-d', 'display_errors=0', '-d', 'log_errors=0', '-d', 'memory_limit=32M', '-d', 'max_memory_limit=32M', dirname(__DIR__).'/Fixtures/exhaust-memory.php', (string) $draw]);
    $process->run();
    expect($process->getOutput())->toBe('recorded');
    expect($process->getExitCode())->toBe(255);
})->with(range(1, 10));

test('without Veille, nothing happens at the end of the process', function () {
    $php = (string) new PhpExecutableFinder()->find();
    $process = new Process([$php, '-r', 'require $argv[1]; echo "done";', dirname(__DIR__, 2).'/vendor/autoload.php'])->mustRun();
    expect($process->getOutput())->toBe('done');
});
