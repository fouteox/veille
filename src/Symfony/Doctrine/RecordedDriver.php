<?php

declare(strict_types=1);

namespace Veille\Symfony\Doctrine;

use Doctrine\DBAL\Driver;
use Doctrine\DBAL\Driver\Connection;
use Doctrine\DBAL\Driver\Middleware\AbstractDriverMiddleware;
use Override;
use SensitiveParameter;
use Veille\Symfony\Recorders\SafeTracker;

final class RecordedDriver extends AbstractDriverMiddleware
{
    public function __construct(Driver $driver, private readonly SafeTracker $tracker)
    {
        parent::__construct($driver);
    }

    #[Override]
    public function connect(#[SensitiveParameter] array $params): Connection
    {
        return new RecordedConnection(parent::connect($params), new QueryTimer($this->tracker, self::database($params['driver'] ?? $params['driverClass'] ?? '')));
    }

    /** How the text of its queries must be read. */
    private static function database(string $driver): string
    {
        return array_find(['mysql', 'pgsql', 'sqlite', 'sqlsrv'], static fn (string $name): bool => stripos($driver, $name) !== false) ?? '';
    }
}
