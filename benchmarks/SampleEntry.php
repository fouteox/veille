<?php

declare(strict_types=1);

namespace Veille\Benchmarks;

use Veille\Entries\EncodedEntry;
use Veille\Entries\Entry;
use Veille\Entries\EntryKind;
use Veille\Entries\Origin;
use Veille\Entries\TraceContext;

/** What one request pays for its entry, without the events of Laravel that bring its queries. */
final class SampleEntry
{
    public static function encode(int $queries): EncodedEntry
    {
        $entry = new Entry(EntryKind::Request, 'GET /users/{id}', TraceContext::start(), new Origin);
        for ($i = 0; $i < $queries; $i++) {
            // All different: the most expensive case for the masking of the values.
            $entry->query(100, "select id, name from users where email = ? and status_$i = ? order by created_at limit 10", 'mysql');
        }

        return $entry->finish(200, 1000);
    }
}
