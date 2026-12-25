<?php

declare(strict_types=1);

namespace Veille\Console;

use Illuminate\Console\Attributes\Description;
use Illuminate\Console\Attributes\Signature;
use Illuminate\Console\Command;
use RuntimeException;
use Throwable;
use Veille\Installation\Binary;
use Veille\Installation\Installation;

#[Signature('veille:restart')]
#[Description('Stop Veille after its current work, so that its process manager starts the new version')]
final class RestartCommand extends Command
{
    public function handle(Installation $installation, Binary $binary): int
    {
        try {
            $installation->checkAccount();
            $pid = self::runningPid($installation->pidFile());
            if ($pid === null) {
                $this->components->info('No Veille of this application is running.');

                return self::SUCCESS;
            }
            // Before the stop: nothing is recorded until the new version starts.
            $binary->path($this->components->info(...));
            if (! posix_kill($pid, SIGTERM)) {
                throw new RuntimeException("Process $pid: ".posix_strerror(posix_get_last_error()));
            }
        } catch (Throwable $error) {
            $this->components->error('Veille was not stopped. '.$error->getMessage());

            return self::FAILURE;
        }
        $this->components->info('Veille is stopping. Its process manager will start it again.');

        return self::SUCCESS;
    }

    /** The binary holds a lock on this file: without it, the number may be that of another process. */
    private static function runningPid(string $path): ?int
    {
        $file = is_file($path) ? fopen($path, 'r') : false;
        if ($file === false || flock($file, LOCK_SH | LOCK_NB)) {
            return null;
        }
        $pid = (int) stream_get_contents($file);

        return $pid > 0 ? $pid : null;
    }
}
