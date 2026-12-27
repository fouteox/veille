<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use Psr\Clock\ClockInterface;
use Symfony\Component\Messenger\Transport\Serialization\SerializerInterface;
use Symfony\Component\Messenger\Transport\TransportFactoryInterface;

/** @implements TransportFactoryInterface<Queue> */
final readonly class QueueFactory implements TransportFactoryInterface
{
    public function __construct(private ClockInterface $clock) {}

    /** @param array<array-key, mixed> $options */
    public function createTransport(string $dsn, array $options, SerializerInterface $serializer): Queue
    {
        return new Queue($serializer, $this->clock);
    }

    /** @param array<array-key, mixed> $options */
    public function supports(string $dsn, array $options): bool
    {
        return $dsn === 'queue://';
    }
}
