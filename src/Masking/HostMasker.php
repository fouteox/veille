<?php

declare(strict_types=1);

namespace Veille\Masking;

/** The host of an outgoing request, which is all that is sent of its address. */
final class HostMasker
{
    /**
     * Between two dots, a number or a token names an account: it becomes "*".
     * An IP address or the region of a provider ("eu-west-3") stays readable.
     */
    public static function mask(string $host): string
    {
        return preg_replace('~(?<![^.])(?=[^.:]*\d{5}|(?=[^.:]{16})(?:[^.:\d]*\d){4})[^.:]++~', '*', $host) ?? '*';
    }
}
