<?php

declare(strict_types=1);

namespace Workbench\App\Listeners;

use Illuminate\Contracts\Queue\ShouldQueue;
use Workbench\App\Events\OrderPlaced;

final class SendReceipt implements ShouldQueue
{
    public function handle(OrderPlaced $event): void {}
}
