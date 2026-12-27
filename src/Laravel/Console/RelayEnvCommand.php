<?php

declare(strict_types=1);

namespace Veille\Laravel\Console;

use Illuminate\Console\Attributes\Description;
use Illuminate\Console\Attributes\Signature;

#[Signature('veille:relay-env {host : Address of this server, as seen by the other one}')]
#[Description('Print the settings that let the relay of another server send to this one')]
final class RelayEnvCommand extends BinaryCommand
{
    public function handle(): int
    {
        $host = $this->argument('host');

        return $this->runBinary('relay-env', is_string($host) ? $host : '');
    }
}
