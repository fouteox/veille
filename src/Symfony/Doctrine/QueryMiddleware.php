<?php

declare(strict_types=1);

namespace Veille\Symfony\Doctrine;

use Doctrine\DBAL\Driver;
use Doctrine\DBAL\Driver\Middleware;
use Override;
use Veille\Symfony\Recorders\SafeTracker;

/** The SQL queries of any entry. Those that begin or end a transaction are not counted. */
final readonly class QueryMiddleware implements Middleware
{
    public function __construct(private SafeTracker $tracker) {}

    #[Override]
    public function wrap(Driver $driver): Driver
    {
        return $this->tracker->isRecording() ? new RecordedDriver($driver, $this->tracker) : $driver;
    }
}
