<?php

declare(strict_types=1);

namespace Veille\Laravel\Console;

use Illuminate\Console\Attributes\Description;
use Illuminate\Console\Attributes\Signature;

#[Signature('veille:test-alerts')]
#[Description('Send a test message to each alert channel')]
final class TestAlertsCommand extends BinaryCommand
{
    public function handle(): int
    {
        return $this->runBinary('test-alerts');
    }
}
