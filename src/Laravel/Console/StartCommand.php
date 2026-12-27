<?php

declare(strict_types=1);

namespace Veille\Laravel\Console;

use Illuminate\Console\Attributes\Description;
use Illuminate\Console\Attributes\Signature;

#[Signature('veille')]
#[Description('Start Veille for this application, without Docker')]
final class StartCommand extends BinaryCommand
{
    public function handle(): int
    {
        return $this->runBinary();
    }
}
