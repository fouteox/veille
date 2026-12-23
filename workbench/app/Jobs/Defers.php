<?php

declare(strict_types=1);

namespace Workbench\App\Jobs;

use DomainException;
use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Workbench\App\Support\Database;

final class Defers implements ShouldQueue
{
    use Queueable;

    public function handle(): void
    {
        defer(function (): void {
            Database::read('id', 1);
            throw new DomainException('Refused');
        });
    }
}
