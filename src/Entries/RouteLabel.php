<?php

declare(strict_types=1);

namespace Veille\Entries;

/** The name of a request: its method, then the path of its route, without its values. */
final class RouteLabel
{
    /** Until the route is known, and when there is none. */
    public const string UNMATCHED = 'HTTP (unmatched route)';

    /** @param array<array-key, mixed> $methods those of the framework: any other one comes from the client, and is not copied */
    public static function of(string $method, array $methods, string $path): string
    {
        return (in_array($method, $methods, true) ? $method : 'HTTP').' /'.ltrim($path, '/');
    }
}
