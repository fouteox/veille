<?php

declare(strict_types=1);

namespace Veille\Symfony\Doctrine;

use Doctrine\DBAL\Driver\Middleware\AbstractStatementMiddleware;
use Doctrine\DBAL\Driver\Result;
use Doctrine\DBAL\Driver\Statement;
use Override;

final class RecordedStatement extends AbstractStatementMiddleware
{
    public function __construct(Statement $statement, private readonly QueryTimer $timer, private readonly string $sql)
    {
        parent::__construct($statement);
    }

    #[Override]
    public function execute(): Result
    {
        return $this->timer->time($this->sql, parent::execute(...));
    }
}
