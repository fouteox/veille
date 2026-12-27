<?php

declare(strict_types=1);

namespace Veille\Laravel\Console;

use Illuminate\Console\Attributes\Description;
use Illuminate\Console\Attributes\Signature;
use Illuminate\Console\Command;
use Throwable;
use Veille\Installation\Binary;

#[Signature('veille:restart')]
#[Description('Stop Veille after its current work, so that its process manager starts the new version')]
final class RestartCommand extends Command
{
    public function handle(Binary $binary): int
    {
        try {
            $stopped = $binary->restart($this->components->info(...));
        } catch (Throwable $error) {
            $this->components->error('Veille was not stopped. '.$error->getMessage());

            return self::FAILURE;
        }
        $this->components->info($stopped ? 'Veille is stopping. Its process manager will start it again.' : 'No Veille of this application is running.');

        return self::SUCCESS;
    }
}
