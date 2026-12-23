<?php

declare(strict_types=1);

namespace Veille\Entries;

/** Where the entries of this process come from. */
final readonly class Origin
{
    /** @param string $root folder of the application, removed from the paths that are sent */
    public function __construct(
        public string $server = '',
        public string $release = '',
        public string $root = '',
    ) {}
}
