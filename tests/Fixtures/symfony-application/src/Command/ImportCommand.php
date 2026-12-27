<?php

declare(strict_types=1);

namespace App\Command;

use Doctrine\DBAL\Connection;
use LogicException;
use Symfony\Component\Console\Attribute\Argument;
use Symfony\Component\Console\Attribute\AsCommand;
use Symfony\Component\Scheduler\Attribute\AsCronTask;

#[AsCommand('app:import', 'Copied into a new application')]
#[AsCronTask('0 3 * * *', timezone: 'UTC', arguments: 'success')]
final readonly class ImportCommand
{
    public function __construct(private Connection $database) {}

    public function __invoke(#[Argument] string $end): int
    {
        $this->database->fetchOne('select 1');

        return match ($end) {
            'success' => 0,
            'failure' => 3,
            'exit' => exit(0),
            default => throw new LogicException($end),
        };
    }
}
