<?php

declare(strict_types=1);

namespace Veille\Symfony\Doctrine;

use Doctrine\DBAL\Driver\Connection;
use Doctrine\DBAL\Driver\Middleware\AbstractConnectionMiddleware;
use Doctrine\DBAL\Driver\Result;
use Doctrine\DBAL\Driver\Statement;
use Override;

final class RecordedConnection extends AbstractConnectionMiddleware
{
    /** The transactions of an application inside another one, which are not counted either. */
    private const string SAVEPOINT = '~^(?:SAVEPOINT|RELEASE SAVEPOINT|ROLLBACK TO SAVEPOINT|(?:SAVE|ROLLBACK) TRANSACTION) ~';

    public function __construct(Connection $connection, private readonly QueryTimer $timer)
    {
        parent::__construct($connection);
    }

    #[Override]
    public function prepare(string $sql): Statement
    {
        return new RecordedStatement(parent::prepare($sql), $this->timer, $sql);
    }

    #[Override]
    public function query(string $sql): Result
    {
        return $this->timer->time($sql, fn (): Result => parent::query($sql));
    }

    #[Override]
    public function exec(string $sql): int|string
    {
        return preg_match(self::SAVEPOINT, $sql) === 1 ? parent::exec($sql) : $this->timer->time($sql, fn (): int|string => parent::exec($sql));
    }
}
