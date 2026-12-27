<?php

declare(strict_types=1);

namespace Veille\Installation;

/** Says why nothing arrives, as the package stays silent when it cannot send. */
final readonly class Check
{
    private function __construct(
        public bool $succeeded,
        public string $message,
        public ?string $warning = null,
    ) {}

    /** @param mixed $server the VEILLE_SERVER setting, with which Veille is a relay here */
    public static function run(Installation $installation, mixed $server): self
    {
        $uid = function_exists('posix_geteuid') ? posix_geteuid() : null;
        $account = 'Account '.($uid === null ? 'unknown' : (posix_getpwuid($uid)['name'] ?? 'unknown')." (UID $uid)");
        $obstacle = $installation->whyDisabled() ?? $installation->obstacle();
        if ($obstacle !== null) {
            return new self(false, "$account: $obstacle");
        }

        return new self(
            true,
            "$account: ".(is_string($server) && $server !== ''
                ? "connected to the relay. Its own log says whether it reaches $server, which is not checked here."
                : 'connected to Veille, or to its relay.'),
            $uid === 0 ? 'root ignores permissions. Run this again under the account of PHP, for example with sudo -u www-data.' : null,
        );
    }
}
