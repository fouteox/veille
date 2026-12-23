<?php

declare(strict_types=1);

namespace Veille\Benchmarks;

use PhpBench\Attributes as Bench;
use RuntimeException;
use Veille\Transport;

/**
 * Each request on its own, 10 ms apart, for the percentiles. Conclusive only when the application and Veille
 * have a dedicated machine each. See docs/benchmarking.md.
 */
#[Bench\Groups(['latency'])]
#[Bench\Executor('local')]
#[Bench\Revs(1)]
#[Bench\Iterations(1000)]
#[Bench\Sleep(10_000)]
final class LatencyBench
{
    private const int QUERIES = 5;

    /** PHPBench creates this object again for each request. */
    private static ?Transport $kept = null;

    /** What the measurement itself costs. */
    public function benchNothing(): void {}

    public function benchEncode(): void
    {
        SampleEntry::encode(self::QUERIES);
    }

    /** As PHP-FPM does by default. */
    public function benchSendOnANewConnection(): void
    {
        self::send(self::transport());
    }

    /** As a worker does, or PHP-FPM with VEILLE_FPM_PERSISTENT. */
    public function benchSendOnTheSameConnection(): void
    {
        self::send(self::$kept ??= self::transport());
    }

    private static function transport(): Transport
    {
        return new Transport((string) getenv('VEILLE_SOCKET'));
    }

    private static function send(Transport $transport): void
    {
        $entry = SampleEntry::encode(self::QUERIES);
        if (! $transport->send($entry->bytes, $entry->events)) {
            throw new RuntimeException('VEILLE_SOCKET does not name the socket of a running Veille');
        }
    }
}
