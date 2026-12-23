<?php

declare(strict_types=1);

namespace Veille\Entries;

/** What an entry shares with the jobs and commands it starts. */
final readonly class TraceContext
{
    /**
     * @param  int  $samplePercent  share of the traces that keep their details
     * @param  bool  $kept  whether this trace is one of them
     * @param  int  $user  fingerprint of the user, 0 when there is none
     */
    public function __construct(
        public int $id,
        public int $samplePercent,
        public bool $kept,
        public int $user = 0,
    ) {}

    /** The whole trace is kept or not: the choice is made once, by its first entry. */
    public static function start(int $samplePercent = 100): self
    {
        return new self(
            random_int(1, PHP_INT_MAX),
            $samplePercent,
            $samplePercent === 100 || random_int(1, 100) <= $samplePercent,
        );
    }

    /** @return array{id: int, samplePercent: int, kept: bool, user: int} */
    public function toArray(): array
    {
        return ['id' => $this->id, 'samplePercent' => $this->samplePercent, 'kept' => $this->kept, 'user' => $this->user];
    }

    /** @param mixed $values what a queue or an environment variable brought back */
    public static function fromArray(mixed $values): ?self
    {
        if (! is_array($values)) {
            return null;
        }
        [$id, $samplePercent, $kept, $user] = [$values['id'] ?? null, $values['samplePercent'] ?? null, $values['kept'] ?? null, $values['user'] ?? null];
        if (! is_int($id) || $id < 1 || ! is_int($samplePercent) || $samplePercent < 0 || $samplePercent > 100
            || ! is_bool($kept) || ! is_int($user)) {
            return null;
        }

        return new self($id, $samplePercent, $kept, $user);
    }
}
