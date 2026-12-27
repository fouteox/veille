<?php

declare(strict_types=1);

namespace Veille\Laravel\Console;

use Illuminate\Console\Attributes\Description;
use Illuminate\Console\Attributes\Signature;

#[Signature('veille:url')]
#[Description('Show the address of the dashboard, with its password')]
final class UrlCommand extends BinaryCommand
{
    public function handle(): int
    {
        return $this->runBinary('url');
    }
}
