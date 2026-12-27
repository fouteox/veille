<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use Psr\Clock\ClockInterface;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\Stamp\DelayStamp;
use Symfony\Component\Messenger\Transport\Serialization\SerializerInterface;
use Symfony\Component\Messenger\Transport\TransportInterface;

/**
 * In the memory of the test. The one of Symfony loses its messages when the application resets its services, and gives
 * again those that are not finished.
 */
final class Queue implements TransportInterface
{
    /** @var list<array{array{body: string, headers?: array<string, string>}, float}> each message, and when a worker may take it */
    private array $messages = [];

    public function __construct(private readonly SerializerInterface $serializer, private readonly ClockInterface $clock) {}

    /** @return list<Envelope> */
    public function get(): iterable
    {
        $now = (float) $this->clock->now()->format('U.u');
        $first = array_find_key($this->messages, static fn (array $message): bool => $message[1] <= $now);

        return $first === null ? [] : [$this->serializer->decode(array_splice($this->messages, $first, 1)[0][0])];
    }

    public function ack(Envelope $envelope): void {}

    public function reject(Envelope $envelope): void {}

    public function send(Envelope $envelope): Envelope
    {
        $delay = $envelope->last(DelayStamp::class)?->getDelay() ?? 0;
        $this->messages[] = [$this->serializer->encode($envelope), (float) $this->clock->now()->format('U.u') + $delay / 1000];

        return $envelope;
    }
}
