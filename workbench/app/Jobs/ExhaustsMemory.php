<?php

declare(strict_types=1);

namespace Workbench\App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Illuminate\Queue\Attributes\Tries;
use Workbench\App\Support\Database;
use Workbench\App\Support\Memory;

#[Tries(1)]
final class ExhaustsMemory implements ShouldQueue
{
    use Queueable;

    public function handle(): void
    {
        Database::read('id', 2);
        Memory::exhaust();
    }
}
