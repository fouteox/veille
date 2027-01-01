<?php

declare(strict_types=1);

use Symfony\Component\Process\Process;
use Veille\Tests\Support\Port;
use Veille\Tests\Support\Processes;

it('downloads a program in an application of Symfony, with or without its HttpClient', function (string $code) {
    $root = dirname(__DIR__, 2);
    $host = '127.0.0.1:'.Port::free();
    $processes = new Processes;
    $processes->start(new Process([PHP_BINARY, '-S', $host, "$root/tests/Fixtures/service.php"]));
    $processes->waitUntil(fn (): bool => Port::isOpen($host));
    $download = static function (string $path) use ($root, $host, $code): Process {
        $process = new Process([PHP_BINARY, '-r', "require '$root/$code'; echo Veille\Symfony\Download::get('http://$host$path');"]);
        $process->run();

        return $process;
    };

    [$program, $error] = [$download('/program'), $download('/broken')];
    $processes->stop();

    expect($program->getOutput())->toBe('the content')
        ->and($error->isSuccessful())->toBeFalse()
        ->and($error->getOutput().$error->getErrorOutput())->toContain('503');
    // This file alone finds no other class.
})->with(['vendor/autoload.php', 'src/Symfony/Download.php']);
