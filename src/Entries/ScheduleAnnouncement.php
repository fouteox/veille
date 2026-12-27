<?php

declare(strict_types=1);

namespace Veille\Entries;

use Veille\Masking\Text;

/** What the scheduler announces each time it runs: when each task must run next. */
final class ScheduleAnnouncement
{
    /** A frame of the protocol holds 16 KiB, here with 15 bytes of header. The tasks beyond are not watched. */
    private const int MAX_TASKS_BYTES = 16_384 - 15;

    private const int MAX_NAME = 255;

    private string $tasks = '';

    private int $count = 0;

    /** @param ?float $startedAt when this run of the scheduler had to start, in Unix seconds, now by default */
    public function __construct(private readonly ?float $startedAt = null) {}

    /**
     * @param  string  $name  already masked, that of the entries of this task
     * @param  int  $nextRunAt  Unix seconds
     */
    public function add(string $name, int $nextRunAt): void
    {
        $name = Text::line($name, self::MAX_NAME)->value;
        $task = "\x92".EntryEncoder::text($name)."\xce".pack('N', $nextRunAt);
        if (strlen($this->tasks) + strlen($task) <= self::MAX_TASKS_BYTES) {
            $this->tasks .= $task;
            $this->count++;
        }
    }

    /** The frame of this run. */
    public function encode(): string
    {
        return EntryEncoder::withLength(
            "\x94\x01\x03\xcf".pack('J', (int) (($this->startedAt ?? microtime(true)) * 1e6))."\xdc".pack('n', $this->count).$this->tasks
        );
    }
}
