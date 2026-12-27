<?php

declare(strict_types=1);

namespace Veille\Symfony\Doctrine;

use Throwable;
use Veille\Symfony\Recorders\SafeTracker;

/** Runs the queries of one connection. */
final readonly class QueryTimer
{
    /** @param string $database how to read the text of the queries, empty when it is not known */
    public function __construct(private SafeTracker $tracker, private string $database) {}

    /**
     * @template T
     *
     * @param  callable(): T  $query
     * @return T
     */
    public function time(string $sql, callable $query): mixed
    {
        $start = hrtime(true);
        $error = null;
        try {
            return $query();
        } catch (Throwable $error) {
            throw $error;
        } finally {
            $durationUs = intdiv(hrtime(true) - $start, 1000);
            $this->tracker->query($durationUs, $sql, $this->database, $error);
        }
    }
}
