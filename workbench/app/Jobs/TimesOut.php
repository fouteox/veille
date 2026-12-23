<?php

declare(strict_types=1);

namespace Workbench\App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Illuminate\Queue\Attributes\Timeout;
use Illuminate\Queue\Attributes\Tries;
use Workbench\App\Support\Database;

#[Tries(1)]
#[Timeout(1)]
final class TimesOut implements ShouldQueue
{
    use Queueable;

    public function handle(): void
    {
        Database::read('id', 2);
        sleep(30);
    }
}
