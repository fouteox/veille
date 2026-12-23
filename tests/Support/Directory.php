<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use Illuminate\Support\Str;

final class Directory
{
    /** A new, empty folder. Its path is short: that of a Unix socket is limited to about 100 bytes. */
    public static function temporary(): string
    {
        $path = '/tmp/veille-'.Str::random(8);
        mkdir($path, 0755);

        return $path;
    }
}
