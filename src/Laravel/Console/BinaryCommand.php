<?php

declare(strict_types=1);

namespace Veille\Laravel\Console;

use Illuminate\Console\Command;
use Throwable;
use Veille\Installation\Binary;

/** A command given to the binary, which takes the place of this process. */
abstract class BinaryCommand extends Command
{
    protected function runBinary(string ...$arguments): int
    {
        try {
            $this->laravel->make(Binary::class)->run((array) config('veille.settings'), $this->components->info(...), ...$arguments);
        } catch (Throwable $error) {
            $this->components->error($error->getMessage());

            return self::FAILURE;
        }
    }
}
