<?php

declare(strict_types=1);

namespace Workbench\App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use LogicException;
use Workbench\App\Support\Database;

final class ReportsError implements ShouldQueue
{
    use Queueable;

    public function handle(): void
    {
        Database::read('email', 1);
        report(new LogicException('Not Found'));
    }
}
