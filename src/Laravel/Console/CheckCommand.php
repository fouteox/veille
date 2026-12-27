<?php

declare(strict_types=1);

namespace Veille\Laravel\Console;

use Illuminate\Console\Attributes\Description;
use Illuminate\Console\Attributes\Signature;
use Illuminate\Console\Command;
use Veille\Installation\Check;
use Veille\Installation\Installation;

#[Signature('veille:check')]
#[Description('Check that this system account can reach Veille')]
final class CheckCommand extends Command
{
    public function handle(Installation $installation): int
    {
        $check = Check::run($installation, config('veille.settings.VEILLE_SERVER'));
        if (! $check->succeeded) {
            $this->components->error($check->message);

            return self::FAILURE;
        }
        $this->components->info($check->message);
        if ($check->warning !== null) {
            $this->components->warn($check->warning);
        }

        return self::SUCCESS;
    }
}
