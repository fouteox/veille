<?php

declare(strict_types=1);

namespace App\Scheduler;

use Doctrine\DBAL\Connection;
use Symfony\Component\Scheduler\Attribute\AsPeriodicTask;

#[AsPeriodicTask('1 second')]
final readonly class CleanUp
{
    public function __construct(private Connection $database) {}

    public function __invoke(): void
    {
        $this->database->fetchOne('select 1');
    }
}
