<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

/** The format shared with the server, protocol/v1.json. */
final readonly class Protocol
{
    /**
     * @param  array<string, int>  $maxBytes  of each text, beyond which the server refuses the frame
     * @param  array<string, int>  $trace  limits that the package keeps by itself
     * @param  array<int, list<string>>  $arrays  names of the fields, by type of frame
     * @param  array<string, int>  $kinds
     * @param  array<string, int>  $levels  status of a line of the log
     * @param  array<string, int>  $bits
     * @param  array<string, int>  $statuses  those that no server sends
     * @param  array<string, int>  $thresholds  what the package and the server judge the same way
     * @param  array<string, string>  $labels  names that the package invents
     * @param  array<string, non-empty-string>  $stack  what the package writes in a stack in place of a call
     * @param  array<string, non-empty-string>  $vectors  expected frames, in hexadecimal
     */
    private function __construct(
        public int $maxFrameBytes,
        public string $defaultSocket,
        public string $lossesExtension,
        public array $maxBytes,
        public array $trace,
        public array $arrays,
        public array $kinds,
        public array $levels,
        public array $bits,
        public array $statuses,
        public array $thresholds,
        public array $labels,
        public array $stack,
        public array $vectors,
    ) {}

    public static function read(): self
    {
        static $protocol = null;
        if ($protocol instanceof self) {
            return $protocol;
        }
        /** @var array{stream: array{max_event_bytes: int, default_socket: string, losses_extension: string}, trace: array{max_details: int, max_detail_label_bytes: int, max_bytes: int, max_log_lines: int}, fields: array<string, array{mixed, mixed, 2?: int}>, arrays: array<int, list<string>>, kinds: array<string, int>, levels: array<string, int>, bits: array<string, int>, statuses: array<string, int>, thresholds: array<string, int>, labels: array<string, string>, stack: array<string, non-empty-string>, stream_vectors: array<string, non-empty-string>} $json */
        $json = json_decode((string) file_get_contents(__DIR__.'/../../protocol/v1.json'), true, flags: JSON_THROW_ON_ERROR);

        $texts = array_filter($json['fields'], static fn (array $field): bool => $field[0] === 'utf8');
        $maxBytes = ['detail' => $json['trace']['max_detail_label_bytes'], ...array_map(static fn (array $field): int => $field[2] ?? 0, $texts)];

        return $protocol = new self($json['stream']['max_event_bytes'], $json['stream']['default_socket'], $json['stream']['losses_extension'], $maxBytes, $json['trace'], $json['arrays'], $json['kinds'], $json['levels'], $json['bits'], $json['statuses'], $json['thresholds'], $json['labels'], $json['stack'], $json['stream_vectors']);
    }
}
