<?php

declare(strict_types=1);

namespace Veille\Console;

use Illuminate\Console\Attributes\Description;
use Illuminate\Console\Attributes\Signature;

#[Signature('veille:mcp {--revoke : Close this access}')]
#[Description('Let a coding assistant read what Veille knows, and print its settings')]
final class McpCommand extends BinaryCommand
{
    public function handle(): int
    {
        return $this->runBinary('mcp', ...($this->option('revoke') === true ? ['--revoke'] : []));
    }
}
