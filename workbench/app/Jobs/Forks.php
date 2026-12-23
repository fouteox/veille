<?php

declare(strict_types=1);

namespace Workbench\App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Workbench\App\Support\Database;

final class Forks implements ShouldQueue
{
    use Queueable;

    public function handle(): void
    {
        Database::read('id', 1);
        $child = pcntl_fork();
        if ($child === 0) {
            // Its own job is sent, but it does not finish the one of its parent.
            dispatch_sync(new Nested);
            exit(0);
        }
        pcntl_waitpid($child, $status);
    }
}
