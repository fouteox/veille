<?php

declare(strict_types=1);

namespace Veille\Console;

use Illuminate\Console\Command;
use Throwable;
use Veille\Installation\Binary;
use Veille\Installation\Installation;

/** A command given to the binary: this process becomes it, so no PHP stays in memory and signals arrive directly. */
abstract class BinaryCommand extends Command
{
    protected function runBinary(string ...$arguments): int
    {
        if (! function_exists('pcntl_exec')) {
            $this->components->error('The "pcntl" PHP extension is missing on the command line. Without it, run Veille with Docker.');

            return self::FAILURE;
        }
        try {
            $installation = $this->laravel->make(Installation::class);
            $installation->prepare();
            $binary = $this->laravel->make(Binary::class)->path($this->components->info(...));
        } catch (Throwable $error) {
            $this->components->error($error->getMessage());

            return self::FAILURE;
        }
        // Returns only if the system refuses this binary.
        @pcntl_exec($binary, $arguments, $this->settings($installation));
        $this->components->error("$binary: ".pcntl_strerror(pcntl_get_last_error()));

        return self::FAILURE;
    }

    /**
     * Nothing else of the environment is given: it holds the secrets of the application.
     *
     * @return array<string, string>
     */
    private function settings(Installation $installation): array
    {
        $settings = ['VEILLE_SOCKET' => $installation->localSocket(), 'VEILLE_DATA' => $installation->dataDirectory()];
        foreach ((array) config('veille.settings') as $name => $value) {
            if (is_scalar($value) && $value !== '') {
                $settings[(string) $name] = (string) $value;
            }
        }

        return $settings;
    }
}
