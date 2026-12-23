<?php

declare(strict_types=1);

namespace Workbench\App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Illuminate\Queue\Attributes\Tries;

#[Tries(2)]
final class Releases implements ShouldQueue
{
    use Queueable;

    public function handle(): void
    {
        if ($this->attempts() === 1) {
            $this->release(1);
        }
    }
}
