<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use MessagePack\Unpacker;
use UnexpectedValueException;
use Veille\Entries\EntryKind;

/** A frame of the stream, its values named by the protocol. */
final readonly class Frame
{
    /** @param array<string, mixed> $fields */
    private function __construct(private array $fields) {}

    /** @return list<self> each with the name of its application */
    public static function all(string $bytes): array
    {
        $protocol = Protocol::read();
        $stream = new Unpacker($bytes);
        $frames = [];
        $application = '';
        while ($stream->hasRemaining()) {
            $length = (int) hexdec(bin2hex($stream->read(2)));
            $before = $stream->getRemainingCount();
            $values = $stream->unpack();
            $type = is_array($values) ? $values[1] ?? null : null;
            if ($length > $protocol->maxFrameBytes || $before - $stream->getRemainingCount() !== $length
                || ! is_array($values) || ! is_int($type) || ! isset($protocol->arrays[$type])) {
                throw new UnexpectedValueException('Unknown frame, or not of the announced length');
            }
            $fields = array_combine($protocol->arrays[$type], $values);
            foreach (array_filter($fields, is_string(...)) as $name => $text) {
                $most = $protocol->maxBytes[$type === 2 ? 'detail' : $name] ?? null;
                if ($most !== null && (strlen($text) > $most || ! mb_check_encoding($text, 'UTF-8'))) {
                    throw new UnexpectedValueException("$name is not a text of $most bytes at most");
                }
            }
            if (isset($fields['application'])) {
                $application = $fields['application'];
            } else {
                $frames[] = new self([...$fields, 'application' => $application]);
            }
        }

        return $frames;
    }

    /** The entry always comes first. */
    public static function first(string $bytes): self
    {
        return self::all($bytes)[0];
    }

    /** @return list<mixed> */
    public function get(string ...$names): array
    {
        return array_map(fn (string $name): mixed => $this->fields[$name], array_values($names));
    }

    public function int(string $name): int
    {
        $value = $this->fields[$name];

        return is_int($value) ? $value : throw new UnexpectedValueException("$name is not a number");
    }

    public function text(string $name): string
    {
        $value = $this->fields[$name];

        return is_string($value) ? $value : throw new UnexpectedValueException("$name is not a text");
    }

    /** Identifiers and keys use the 64 bits: PHP reads the largest ones as text. */
    public function id(string $name): string
    {
        $value = $this->fields[$name];

        return is_int($value) || is_string($value) ? (string) $value : throw new UnexpectedValueException("$name is not an identifier");
    }

    /** @return array<string, int> next run of each task */
    public function tasks(): array
    {
        $tasks = [];
        foreach (is_array($this->fields['tasks']) ? $this->fields['tasks'] : [] as $task) {
            if (! is_array($task) || ! is_string($task[0] ?? null) || ! is_int($task[1] ?? null)) {
                throw new UnexpectedValueException('Unreadable task');
            }
            $tasks[$task[0]] = $task[1];
        }

        return $tasks;
    }

    public function has(int $flags): bool
    {
        return ($this->int('flags') & $flags) === $flags;
    }

    /** An entry of this kind, or of any kind. */
    public function isEntry(?EntryKind $kind = null): bool
    {
        return $this->fields['type'] === 1 && ($kind === null || $this->fields['kind'] === $kind->value);
    }

    /** A detail of this kind, or of any kind. */
    public function isDetail(?EntryKind $kind = null): bool
    {
        return $this->fields['type'] === 2 && ($kind === null || $this->fields['kind'] === $kind->value);
    }

    public function isSchedule(): bool
    {
        return $this->fields['type'] === 3;
    }
}
