<?php

declare(strict_types=1);

namespace Veille\Entries;

/** The frames of an entry and of its details, ready to send. */
final readonly class EncodedEntry
{
    public function __construct(
        public string $bytes,
        public int $events,
    ) {}
}
