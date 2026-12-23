<?php

declare(strict_types=1);

use Veille\Tests\Support\Clock;
use Veille\Tests\TestCase;
use Workbench\App\Support\Canary;

Clock::install();

pest()->beforeEach(fn () => Clock::freeze())
    ->afterEach(fn () => Clock::release())
    ->in('Unit');

pest()->extend(TestCase::class)->in('Feature');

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
