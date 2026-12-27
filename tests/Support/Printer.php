<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use Doctrine\DBAL\Connection;
use LogicException;
use Symfony\Component\Messenger\Attribute\AsMessageHandler;
use Symfony\Component\Messenger\Handler\Acknowledger;
use Symfony\Component\Messenger\Handler\BatchHandlerInterface;
use Symfony\Component\Messenger\Handler\BatchHandlerTrait;

/** Waits for three receipts, then prints them together. */
#[AsMessageHandler]
final class Printer implements BatchHandlerInterface
{
    use BatchHandlerTrait;

    public function __construct(private readonly Connection $database) {}

    public function __invoke(Receipt $receipt, ?Acknowledger $ack = null): mixed
    {
        return $this->handle($receipt, $ack);
    }

    /** @param list<array{Receipt, Acknowledger}> $jobs */
    private function process(array $jobs): void
    {
        $this->database->fetchOne('select 1');
        foreach ($jobs as [$receipt, $ack]) {
            $receipt->isPrintable ? $ack->ack() : $ack->nack(new LogicException('Out of paper'));
        }
    }

    private function getBatchSize(): int
    {
        return 3;
    }
}
