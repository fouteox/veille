<?php

declare(strict_types=1);

namespace Workbench\App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Workbench\App\Support\Database;

final class Sleeps implements ShouldQueue
{
    use Queueable;

    public function handle(): void
    {
        Database::read('name', 3);
        sleep(30);
    }
}
