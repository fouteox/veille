<?php

declare(strict_types=1);

namespace Veille\Benchmarks;

use PhpBench\Attributes as Bench;

/** The mean cost of an entry, to compare two versions on any machine. See docs/benchmarking.md. */
final class EntryBench
{
    /** @return iterable<string, array{queries: int}> */
    public function queries(): iterable
    {
        yield 'no query' => ['queries' => 0];
        yield '5 queries' => ['queries' => 5];
        yield '50 queries' => ['queries' => 50];
    }

    /** @param array{queries: int} $params */
    #[Bench\Groups(['encode'])]
    #[Bench\ParamProviders('queries')]
    #[Bench\Warmup(1)]
    #[Bench\Revs(200)]
    #[Bench\Iterations(10)]
    public function benchEncode(array $params): void
    {
        SampleEntry::encode($params['queries']);
    }
}
