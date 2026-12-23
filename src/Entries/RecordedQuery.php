<?php

declare(strict_types=1);

namespace Veille\Entries;

use Veille\Masking\SqlMasker;

/** A SQL text as the application wrote it, and how many times an entry ran it. */
final class RecordedQuery
{
    private const int MAX_LABEL = 12_288;

    public int $count = 0;

    /** Line of the application that repeats this query, empty when it is not known. */
    public string $location = '';

    /** Laravel repeats this query for itself, without any line of the application. */
    public bool $internal = false;

    private ?Label $label = null;

    public function __construct(
        private readonly string $sql,
        private readonly string $driver,
    ) {}

    /** The masked query. Masking is slow, so it is done once and only on demand. */
    public function label(): Label
    {
        return $this->label ??= Label::of(SqlMasker::mask($this->sql, $this->driver), self::MAX_LABEL);
    }

    /** Counts another SQL text that gives the same masked query. */
    public function merge(self $other): void
    {
        $this->count += $other->count;
        if ($this->location === '') {
            $this->location = $other->location;
        }
    }
}
