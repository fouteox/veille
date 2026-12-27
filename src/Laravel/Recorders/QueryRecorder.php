<?php

declare(strict_types=1);

namespace Veille\Laravel\Recorders;

use Illuminate\Database\Events\QueryExecuted;
use Veille\Recorders\EntryTracker;

/** The SQL queries of any entry. Those that fail come with their exception, see Entry::report(). */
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
