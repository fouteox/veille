<?php

declare(strict_types=1);

namespace Workbench\App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Illuminate\Queue\Attributes\Tries;
use Workbench\App\Support\Database;

#[Tries(1)]
final class Killed implements ShouldQueue
{
    use Queueable;

    public function handle(): void
    {
        Database::read('id', 1);
        posix_kill(posix_getpid(), SIGKILL);
    }
}
