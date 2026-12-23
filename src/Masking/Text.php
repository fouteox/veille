<?php

declare(strict_types=1);

namespace Veille\Masking;

/** A text that may have been truncated. */
final readonly class Text
{
    public function __construct(
        public string $value,
        public bool $truncated = false,
    ) {}

    /** A single line of valid UTF-8, without control characters. */
    public static function line(string $text, int $maxBytes): self
    {
        $truncated = strlen($text) > $maxBytes;
        if (! $truncated && preg_match('/[^ -~]/', $text) === 0) {
            return new self($text);
        }
        // A few more bytes, as the last character may be cut in the middle.
        $text = mb_scrub(substr($text, 0, $maxBytes + 4), 'UTF-8');
        $text = preg_replace('/\p{Cc}/u', ' ', $text) ?? '';

        return new self(mb_strcut($text, 0, $maxBytes, 'UTF-8'), $truncated);
    }
}
