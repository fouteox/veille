<?php

declare(strict_types=1);

namespace Workbench\App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Workbench\App\Support\Database;

final class DispatchesOthers implements ShouldQueue
{
    use Queueable;

    public function handle(): void
    {
        Database::read('id', 1);
        dispatch_sync(new Nested);
        dispatch(new Succeeds);
        Database::read('email', 1);
    }
}
