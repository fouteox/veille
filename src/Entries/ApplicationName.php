<?php

declare(strict_types=1);

namespace Veille\Entries;

use Veille\Masking\Text;

/** What tells the applications of a same Veille apart. */
final class ApplicationName
{
    private const int MAX_BYTES = 255;

    /** The frame that precedes those of this application. Empty without a name: Veille then takes them for its first one. */
    public static function encode(string $name): string
    {
        $name = trim(Text::line($name, self::MAX_BYTES)->value);

        return $name === '' ? '' : EntryEncoder::withLength("\x93\x01\x04\xda".pack('n', strlen($name)).$name);
    }
}
