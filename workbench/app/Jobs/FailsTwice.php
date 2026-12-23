<?php

declare(strict_types=1);

namespace Workbench\App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Illuminate\Queue\Attributes\Tries;
use LogicException;
use RuntimeException;

#[Tries(1)]
final class FailsTwice implements ShouldQueue
{
    use Queueable;

    public function handle(): void
    {
        throw new RuntimeException('Order unavailable');
    }

    public function failed(): void
    {
        throw new LogicException('Nobody to tell');
    }
}
