<?php

declare(strict_types=1);

namespace Veille\Entries;

/** The names of the scheduled tasks. One that has several schedules takes that of each task, which could hide another. */
final class TaskNames
{
    /** @var array<array-key, array<string, true>> the schedules of the tasks that have each name */
    private array $schedules = [];

    /** @param string $schedule empty when nothing says it in words */
    public function add(string $name, string $schedule): void
    {
        $this->schedules[$name][$schedule] = true;
    }

    public function of(string $name, string $schedule): string
    {
        return $schedule !== '' && count($this->schedules[$name] ?? []) > 1 ? "$name ($schedule)" : $name;
    }
}
