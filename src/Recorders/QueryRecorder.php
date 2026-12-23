<?php

declare(strict_types=1);

namespace Veille\Recorders;

use Illuminate\Database\Events\QueryExecuted;

/** The SQL queries of any entry. Those that fail come with their exception, see EntryTracker::report(). */
final readonly class QueryRecorder
{
    public function __construct(private EntryTracker $tracker) {}

    public function register(SafeDispatcher $events): void
    {
        $events->listen(QueryExecuted::class, $this->executed(...));
    }

    private function executed(QueryExecuted $event): void
    {
        $this->tracker->current?->query((int) round(($event->time ?? 0) * 1000), $event->sql, $event->connection->getDriverName());
    }
}
