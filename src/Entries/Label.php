<?php

declare(strict_types=1);

namespace Veille\Entries;

use Veille\Masking\Text;

/** The name of an entry or of a detail, and the key that groups those with the same name. */
final readonly class Label
{
    private function __construct(
        public string $key,
        public string $text,
        public int $flags,
    ) {}

    /** @param Text $text already masked: the key is that of the whole text, before it is truncated */
    public static function of(Text $text, int $maxBytes): self
    {
        $line = Text::line($text->value, $maxBytes);

        return new self(self::key($text->value), $line->value, $text->truncated || $line->truncated ? Flag::CUT_TEXT : 0);
    }

    /** XXH3 in 64 bits, where zero means no key. */
    public static function key(string $text): string
    {
        $key = hash('xxh3', $text, true);

        return $key === EntryEncoder::NO_KEY ? "\0\0\0\0\0\0\0\1" : $key;
    }
}
