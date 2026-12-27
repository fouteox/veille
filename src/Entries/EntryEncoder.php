<?php

declare(strict_types=1);

namespace Veille\Entries;

use Veille\Masking\ErrorReport;
use Veille\Masking\HostMasker;
use Veille\Masking\MessageMasker;
use Veille\Masking\StackFormatter;
use Veille\Masking\Text;

/**
 * Writes an entry in the format of protocol/v1.json: MessagePack arrays, each after its length on two bytes.
 *
 * pack() writes them directly. The MessagePack library for PHP has no unsigned 64-bit integers, which half of
 * the keys need, and the application would have to install it.
 */
final readonly class EntryEncoder
{
    public const string NO_KEY = "\0\0\0\0\0\0\0\0";

    private const int MAX_BYTES = 131_072;

    /** Always left for the entry itself, whatever its texts. */
    private const int MAX_ENTRY_BYTES = 16_384;

    private const int MAX_LABEL = 4096;

    private const int MAX_SHORT_TEXT = 255;

    private const int MAX_UINT32 = 0xFFFFFFFF;

    /** An array of 28 values, in version 1 of the protocol, of type "entry". */
    private const string ENTRY = "\xdc\x00\x1c\x01\x01";

    /** An array of 12 values, in version 1 of the protocol, of type "detail". */
    private const string DETAIL = "\x9c\x01\x02";

    /** Trace and entry, the same in all the frames. */
    private string $ids;

    public function __construct(private Entry $entry)
    {
        $this->ids = self::ids($entry->trace->id, $entry->id);
    }

    /** A line of the log on its own: always kept, whatever the sampling of its entry. */
    public static function line(int $traceId, int $entryId, string $level, int $timeUs, Label $label): string
    {
        return self::withLength(self::DETAIL
            .self::header(self::ids($traceId, $entryId), EntryKind::Line, $label->key, self::level($level), $timeUs, 0, 100, Flag::KEPT | Flag::DETAIL | $label->flags)
            .self::text($label->text));
    }

    /** @param list<array{string, string, int}> $log level, message and time of the lines that precede the error */
    public function encode(int $status, int $durationUs, ?ErrorReport $error, array $log): EncodedEntry
    {
        $entry = $this->entry;
        [$lines, $logged] = $this->lines($log);
        [$details, $sent] = $entry->trace->kept ? $this->details(self::MAX_BYTES - self::MAX_ENTRY_BYTES - strlen($lines)) : ['', 0];
        $repeated = $this->mostRepeated();
        $label = Label::of(new Text($entry->label), self::MAX_LABEL);
        $flags = $label->flags
            | ($entry->trace->kept ? Flag::KEPT : 0)
            | ($error !== null ? Flag::EXCEPTION : 0)
            | ($entry->trace->kept && $sent < $entry->queryCount + $entry->httpCount ? Flag::MISSING_DETAILS : 0)
            | ($error?->truncated === true ? Flag::CUT_TEXT : 0)
            | ($entry->requeued ? Flag::REQUEUED : 0)
            | ($entry->background ? Flag::BACKGROUND : 0)
            | ($entry->counted ? Flag::COUNTED : 0);
        // Most entries repeat no query: they do not load this class.
        $location = $repeated->location ?? '';
        $location = $location === '' ? '' : new StackFormatter($entry->origin->root)->template($location);
        $frame = self::ENTRY
            .self::header($this->ids, $entry->kind, $label->key, $status, $entry->startUs, $durationUs, $entry->trace->samplePercent, $flags)
            .self::text($label->text === '' ? '[unknown]' : $label->text)
            .pack(
                'CNCJCNCa8CNCJCnCJCJ',
                0xCE, min(self::MAX_UINT32, $entry->queryCount),
                0xCF, $entry->queryUs,
                0xCE, min(self::MAX_UINT32, $repeated->count ?? 0),
                0xCF, $repeated?->label()->key ?? self::NO_KEY,
                0xCE, min(self::MAX_UINT32, $entry->httpCount),
                0xCF, $entry->httpUs,
                0xCD, $entry->attempt,
                0xCF, $entry->waitedUs,
                0xCF, $entry->user,
            )
            .self::text($error->class ?? '')
            .self::text($error->message ?? '')
            .self::text($error->stack ?? '');
        foreach ([$entry->queue, $entry->origin->server, $entry->origin->release, $location] as $text) {
            $frame .= self::text(Text::line($text, self::MAX_SHORT_TEXT)->value);
        }

        return new EncodedEntry(self::withLength($frame).$lines.$details, 1 + $logged + $sent);
    }

    /**
     * The frames of the lines of the log, and how many there are. They come before the queries, which can fill the
     * stream.
     *
     * @param  list<array{string, string, int}>  $log
     * @return array{string, int}
     */
    private function lines(array $log): array
    {
        $frames = '';
        $known = [];
        foreach ($log as [$level, $message, $timeUs]) {
            $label = Label::of(MessageMasker::message($message, $this->entry->origin->root), MessageMasker::MAX_SENT_BYTES);
            $frames .= $this->detail(EntryKind::Log, $label, self::level($level), $timeUs, 0, $known);
        }

        return [$frames, count($log)];
    }

    /** @return array{string, int} the frames of the queries and outgoing requests, and how many there are */
    private function details(int $maxBytes): array
    {
        $frames = '';
        $sent = 0;
        $hosts = $known = [];
        foreach ($this->entry->details as [$subject, $startUs, $durationUs, $status]) {
            [$kind, $label] = is_string($subject)
                ? [EntryKind::Http, $hosts[$subject] ??= Label::of(new Text(HostMasker::mask($subject)), self::MAX_SHORT_TEXT)]
                : [EntryKind::Query, $subject->label()];
            $frame = $this->detail($kind, $label, $status, $startUs, $durationUs, $known);
            if (strlen($frames) + strlen($frame) > $maxBytes) {
                break;
            }
            $frames .= $frame;
            $sent++;
        }

        return [$frames, $sent];
    }

    /** @param array<string, true> $known the labels already sent in the entry: after that, their key is enough */
    private function detail(EntryKind $kind, Label $label, int $status, int $startUs, int $durationUs, array &$known): string
    {
        $text = isset($known[$label->key]) ? '' : $label->text;
        $known[$label->key] = true;

        return self::withLength(self::DETAIL
            .self::header($this->ids, $kind, $label->key, $status, $startUs, $durationUs, $this->entry->trace->samplePercent, Flag::KEPT | Flag::DETAIL | $label->flags)
            .self::text($text));
    }

    private function mostRepeated(): ?RecordedQuery
    {
        $queries = [];
        $most = null;
        foreach ($this->entry->queries as $index => $query) {
            // Two SQL texts may differ only by their values. Without details, masking them all to tell is not worth it.
            $same = $queries[$this->entry->trace->kept ? $query->label()->key : $index] ??= $query;
            if ($same !== $query) {
                $same->merge($query);
            }
            if (! $same->internal && ($most === null || $same->count > $most->count)) {
                $most = $same;
            }
        }

        return $most;
    }

    /** The values that entries and details have in common, from "status" to "flags". */
    private static function header(string $ids, EntryKind $kind, string $key, int $status, int $startUs, int $durationUs, int $samplePercent, int $flags): string
    {
        return pack(
            'CnCNa18CJCCa8C',
            0xCD, $status,
            0xCE, min(self::MAX_UINT32, max(0, $durationUs)),
            $ids,
            0xCF, $startUs,
            $kind->value,
            0xCF, $key,
            $samplePercent,
        )
            // From 128, MessagePack needs one more byte.
            .($flags < 128 ? '' : "\xcc").chr($flags);
    }

    private static function ids(int $traceId, int $entryId): string
    {
        return "\xcf".pack('J', $traceId)."\xcf".pack('J', $entryId);
    }

    /** An application may add levels to its log. */
    private static function level(string $level): int
    {
        return Entry::LEVELS[$level] ?? Entry::LEVELS['info'];
    }

    /** A text of the protocol, as MessagePack writes one: its length on two bytes, whatever it is. */
    public static function text(string $text): string
    {
        return "\xda".pack('n', strlen($text)).$text;
    }

    public static function withLength(string $frame): string
    {
        return pack('n', strlen($frame)).$frame;
    }
}
