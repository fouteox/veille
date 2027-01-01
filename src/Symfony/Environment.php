<?php

declare(strict_types=1);

namespace Veille\Symfony;

use Veille\Installation\Installation;

/**
 * The settings that every request reads. Most applications set none: through "%env()%", looking for them everywhere a
 * secret may be would cost a third of all that Veille does. The settings of the binary, which has secrets, do so.
 */
final class Environment
{
    /** @return ?string null without this setting, which may also be empty */
    public static function get(string $name): ?string
    {
        // Where Symfony looks, in the same order.
        $value = $_ENV[$name] ?? $_SERVER[$name] ?? getenv($name);

        return is_string($value) ? $value : null;
    }

    public static function isOn(string $name): bool
    {
        return filter_var(self::get($name), FILTER_VALIDATE_BOOL);
    }

    /**
     * In a folder that the next deployment and "cache:clear" keep: Symfony shares its cache when nothing else is set. It is
     * compared here, because "cache:clear" builds the container in another folder.
     *
     * @param  ?string  $shared  null before Symfony shares a folder
     */
    public static function installation(?string $shared, string $cache, string $project, ?string $tests): Installation
    {
        return new Installation(
            ($shared === null || $shared === $cache ? "$project/var" : $shared).'/veille',
            self::get('VEILLE_SOCKET'),
            $tests,
            'php bin/console',
            'Remove this line from .env.local, and from .env.local.php if there is one.',
        );
    }
}
