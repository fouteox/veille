<?php

declare(strict_types=1);

namespace Workbench\App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;

final class Renamed implements ShouldQueue
{
    use Queueable;

    /** An application may put the name of a customer here. */
    public function displayName(): string
    {
        return 'Smith';
    }

    public function handle(): void {}
}
