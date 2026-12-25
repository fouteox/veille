<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use phpmock\Mock;

/** The time seen by Veille during a test. Production code calls PHP directly, which costs nothing. */
final class Clock
{
    public const int START = 1_700_000_000_000_000;

    /** Unix microseconds. */
    public static int $now = self::START;

    private static ?int $identifier = null;

    /** PHP remembers the first function it finds: these must exist before Veille calls them. */
    public static function install(): void
    {
        foreach (self::mocks() as $mock) {
            $mock->define();
        }
    }

    public static function freeze(): void
    {
        self::$now = self::START;
        foreach (self::mocks() as $mock) {
            $mock->enable();
        }
    }

    public static function release(): void
    {
        self::$identifier = null;
        Mock::disableAll();
    }

    /** The next identifiers, for the tests that compare bytes. */
    public static function fixIdentifiers(int $identifier): void
    {
        self::$identifier = $identifier;
    }

    public static function advance(int $microseconds): void
    {
        self::$now += $microseconds;
    }

    public static function seconds(int $offset = 0): float
    {
        return (self::$now + $offset) / 1e6;
    }

    /** @return list<Mock> */
    private static function mocks(): array
    {
        $mocks = array_map(
            static fn (string $namespace): Mock => new Mock($namespace, 'random_int', static fn (int $min, int $max): int => self::$identifier ?? \random_int($min, $max)),
            ['Veille\Entries', 'Veille\Recorders'],
        );
        foreach (['Veille', 'Veille\Entries', 'Veille\Recorders'] as $namespace) {
            $mocks[] = new Mock($namespace, 'microtime', static fn (): float => self::$now / 1e6);
            // Both clocks go at the same pace, without the same origin.
            $mocks[] = new Mock($namespace, 'hrtime', static fn (): int => (self::$now - 1_600_000_000_000_000) * 1000);
        }

        return $mocks;
    }
}
