<?php

declare(strict_types=1);

namespace Workbench\App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Illuminate\Queue\Attributes\Tries;
use RuntimeException;
use Workbench\App\Support\Database;

#[Tries(2)]
final class FailsAlways implements ShouldQueue
{
    use Queueable;

    public function handle(): void
    {
        Database::read('id', 1);
        throw new RuntimeException('Order unavailable');
    }
}
