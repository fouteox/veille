<?php

declare(strict_types=1);

namespace Workbench\App\Jobs;

use GuzzleHttp\Promise\Utils;
use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Workbench\App\Support\Service;

final class WaitsForResponses implements ShouldQueue
{
    use Queueable;

    public function handle(): void
    {
        Utils::unwrap(Service::$pending);
    }
}
