<?php

declare(strict_types=1);

namespace Workbench\App\Jobs;

use DomainException;
use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;

final class FailsAfterResponse implements ShouldQueue
{
    use Queueable;

    public function handle(): void
    {
        throw new DomainException('Refused');
    }
}
