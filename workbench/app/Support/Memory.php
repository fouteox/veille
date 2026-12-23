<?php

declare(strict_types=1);

namespace Workbench\App\Support;

use ArrayObject;

final class Memory
{
    public static function exhaust(): never
    {
        ini_set('memory_limit', (string) (memory_get_usage(true) + (4 << 20)));
        // In small pieces, so that nothing stays free.
        $held = new ArrayObject;
        while (true) {
            $held->append(str_repeat('x', 1000));
        }
    }

    /** What an application may need to report a fatal error. */
    public static function borrow(int $bytes): string
    {
        return str_repeat('x', $bytes);
    }
}
