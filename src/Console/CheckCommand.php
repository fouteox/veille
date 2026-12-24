<?php

declare(strict_types=1);

namespace Veille\Console;

use Illuminate\Console\Attributes\Description;
use Illuminate\Console\Attributes\Signature;
use Illuminate\Console\Command;
use Veille\Installation\Installation;
use Veille\Transport;

/** Says why nothing arrives, as the package stays silent when it cannot send. */
#[Signature('veille:check')]
#[Description('Check that this system account can reach Veille')]
final class CheckCommand extends Command
{
    public function handle(Installation $installation): int
    {
        $uid = function_exists('posix_geteuid') ? posix_geteuid() : null;
        $account = $uid === null ? 'unknown' : (posix_getpwuid($uid)['name'] ?? 'unknown')." (UID $uid)";
        $obstacle = $installation->whyDisabled() ?? self::obstacle($installation->socket());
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

    /** The first thing that stands between this process and Veille. */
    private static function obstacle(string $socket): ?string
    {
        if (strlen($socket) > Transport::MAX_PATH_BYTES) {
            return 'the path of the socket is longer than '.Transport::MAX_PATH_BYTES.' bytes. Install Veille in a shorter path.';
        }
        $folder = '';
        foreach (explode('/', trim(dirname($socket), '/')) as $name) {
            $folder .= '/'.$name;
            if (! is_dir($folder)) {
                return "$folder does not exist. Run php artisan veille or, if Veille runs elsewhere, check that this folder is visible from here.";
            }
            if (! is_executable($folder)) {
                return "$folder is closed to this account.";
            }
        }
        if (! file_exists($socket)) {
            return "$socket does not exist. Veille has not started.";
        }
        if (! is_writable($socket)) {
            return "$socket is closed to this account.";
        }
        if (@stream_socket_client('unix://'.$socket, $code, $message, 1) === false) {
            return "$socket: $message. Check that Veille is running.";
        }

        return null;
    }
}
