<?php

declare(strict_types=1);

namespace Workbench\App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Illuminate\Queue\Attributes\Timeout;
use Illuminate\Queue\Attributes\Tries;
use Workbench\App\Support\Database;

#[Tries(2)]
#[Timeout(1)]
final class TimesOutOnce implements ShouldQueue
{
    use Queueable;

    public function handle(): void
    {
        Database::read('id', 1);
        if ($this->attempts() === 1) {
            sleep(30);
        }
    }
}
