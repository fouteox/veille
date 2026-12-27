<?php

declare(strict_types=1);

namespace Veille\Laravel\Console;

use Illuminate\Console\Attributes\Description;
use Illuminate\Console\Attributes\Signature;
use Illuminate\Console\Command;
use Veille\Installation\Installation;

/** Says why nothing arrives, as the package stays silent when it cannot send. */
#[Signature('veille:check')]
#[Description('Check that this system account can reach Veille')]
final class CheckCommand extends Command
{
    public function handle(Installation $installation): int
    {
        $uid = function_exists('posix_geteuid') ? posix_geteuid() : null;
        $account = $uid === null ? 'unknown' : (posix_getpwuid($uid)['name'] ?? 'unknown')." (UID $uid)";
        $obstacle = $installation->whyDisabled() ?? $installation->obstacle();
        if ($obstacle !== null) {
            $this->components->error("Account $account: $obstacle");

            return self::FAILURE;
        }
        $server = config('veille.settings.VEILLE_SERVER');
        $this->components->info("Account $account: ".(is_string($server) && $server !== ''
            ? "connected to the relay. Its own log says whether it reaches $server, which is not checked here."
            : 'connected to Veille, or to its relay.'));
        if ($uid === 0) {
            $this->components->warn('root ignores permissions. Run this again under the account of PHP, for example with sudo -u www-data.');
        }

        return self::SUCCESS;
    }
}
