<?php

declare(strict_types=1);

use phpmock\Mock;
use Veille\Tests\Support\Clock;
use Veille\Tests\SymfonyTestCase;
use Veille\Tests\TestCase;
use Workbench\App\Support\Canary;

Clock::install();
// PHP remembers the first function it finds: those that a test replaces must exist before.
foreach (['function_exists', 'posix_kill', 'stream_socket_client'] as $function) {
    new Mock('Veille\Installation', $function, $function(...))->define();
}

pest()->beforeEach(fn () => Clock::freeze())
    ->afterEach(fn () => Clock::release())
    ->in('Unit');

pest()->extend(TestCase::class)->in('Feature');
pest()->extend(SymfonyTestCase::class)->in('Symfony');

/** A value that must never leave the application. */
const CANARY = Canary::VALUE;

/** An error whose file, line and stack do not depend on the test. */
function errorAt(string $file, int $line, string $message = '', ?Throwable $previous = null): Throwable
{
    $error = new LogicException($message, 0, $previous);
    foreach (['file' => $file, 'line' => $line, 'trace' => []] as $name => $value) {
        new ReflectionProperty(Exception::class, $name)->setValue($error, $value);
    }

    return $error;
}
