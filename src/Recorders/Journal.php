<?php

declare(strict_types=1);

namespace Veille\Recorders;

use Veille\Entries\Entry;
use Veille\Entries\EntryEncoder;
use Veille\Entries\Label;
use Veille\Masking\LogMasker;
use Veille\Masking\MessageMasker;
use Veille\Transport;

/**
 * Every line of the log, when the application asks for it. They wait for the end of the entry, when nobody waits for the
 * application any more, unless there are many: a long job must not hold them all in memory, nor lose them if it dies.
 */
final class Journal
{
    private const int MAX_LINES = 500;

    /** Less than what the stream takes at once. */
    private const int MAX_BYTES = 65_536;

    private const int MAX_AGE_US = 10_000_000;

    /** @var list<array{int, int, string, string, string, int}> trace, entry, level, message, context and time in Unix microseconds */
    private array $lines = [];

    private int $bytes = 0;

    /** Process that wrote these lines. */
    private int $pid = 0;

    /** @var ?array{int, int} trace and entry of the lines written outside any entry, so that they are read together */
    private ?array $outside = null;

    public function __construct(
        private readonly Transport $transport,
        private readonly string $root = '',
    ) {}

    /** @param array<array-key, mixed> $context read at once: what it refers to may change, or hold a lot of memory */
    public function write(?Entry $entry, string $level, string $message, array $context): void
    {
        $this->forgetParentProcess();
        // One byte too many tells the masker that the text is truncated.
        $message = substr($message, 0, MessageMasker::MAX_BYTES + 1);
        $context = $context === [] ? '' : LogMasker::context($context);
        $now = (int) (microtime(true) * 1e6);
        $ids = $entry === null ? $this->outside ??= [random_int(1, PHP_INT_MAX), random_int(1, PHP_INT_MAX)] : [$entry->trace->id, $entry->logId];
        $this->lines[] = [...$ids, $level, $message, $context, $now];
        $this->bytes += strlen($message) + strlen($context);
        if (count($this->lines) >= self::MAX_LINES || $this->bytes >= self::MAX_BYTES || $now - $this->lines[0][5] > self::MAX_AGE_US) {
            $this->flush();
        }
    }

    public function flush(): void
    {
        $this->forgetParentProcess();
        [$lines, $this->lines, $this->bytes, $this->outside] = [$this->lines, [], 0, null];
        $frames = '';
        foreach ($lines as [$trace, $entry, $level, $message, $context, $timeUs]) {
            $text = LogMasker::line($message, $context, $this->root);
            // The protocol wants a text, and an empty line has nothing to say.
            if ($text->value !== '') {
                $frames .= EntryEncoder::line($trace, $entry, $level, $timeUs, Label::of($text, MessageMasker::MAX_SENT_BYTES));
            }
        }
        if ($frames !== '') {
            $this->transport->send($frames, count($lines));
        }
    }

    /** A forked process inherits the lines of its parent, which will send them itself. */
    private function forgetParentProcess(): void
    {
        $pid = (int) getmypid();
        if ($pid !== $this->pid) {
            [$this->pid, $this->lines, $this->bytes, $this->outside] = [$pid, [], 0, null];
        }
    }
}
