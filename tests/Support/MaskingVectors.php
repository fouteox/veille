<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

/** What each package must mask in the same way, protocol/masking.json. */
final readonly class MaskingVectors
{
    /**
     * @param  string  $canary  hidden in the values, and never in what they become
     * @param  list<array{dialect: string, raw: string, masked: string}>  $sql
     * @param  list<array{dialect: string, value: string}>  $sql_values  forms of a value that each dialect accepts
     * @param  list<array{dialect: string, raw: string, masked: string, cut: bool}>  $long_sql
     * @param  list<array{raw: string, masked: string}>  $long_messages
     * @param  array{root: string, common: list<array{raw: string, masked: string}>, php: list<array{raw: string, masked: string}>}  $messages
     * @param  list<array{raw: string, masked: string}>  $queues
     * @param  list<array{raw: string, masked: string}>  $hosts
     * @param  list<array{hex: string, max_bytes: int, line: string, cut: bool}>  $lines
     * @param  array{root: string, messages: array{common: list<array{raw: string, masked: string}>, php: list<array{raw: string, masked: string}>}, contexts: list<array{context: array<array-key, mixed>, line: string}>}  $log
     */
    private function __construct(
        public string $canary,
        public array $sql,
        public array $sql_values,
        public array $long_sql,
        public array $long_messages,
        public array $messages,
        public array $queues,
        public array $hosts,
        public array $lines,
        public array $log,
    ) {}

    public static function read(): self
    {
        /** @var array{canary: string, sql: list<array{dialect: string, raw: string, masked: string}>, sql_values: list<array{dialect: string, value: string}>, long_sql: list<array{dialect: string, raw: list<array{string, int}>, masked: string, cut: bool}>, long_messages: list<array{raw: list<array{string, int}>, masked: string}>, messages: array{root: string, common: list<array{raw: string, masked: string}>, php: list<array{raw: string, masked: string}>}, queues: list<array{raw: string, masked: string}>, hosts: list<array{raw: string, masked: string}>, lines: list<array{hex: string, max_bytes: int, line: string, cut: bool}>, log: array{root: string, messages: array{common: list<array{raw: string, masked: string}>, php: list<array{raw: string, masked: string}>}, contexts: list<array{context: array<array-key, mixed>, line: string}>}} $json */
        $json = json_decode((string) file_get_contents(__DIR__.'/../../protocol/masking.json'), true, flags: JSON_THROW_ON_ERROR);

        // The file only says how many times each part of a long text comes.
        /** @param array{string, int} $part */
        $repeat = static fn (array $part): string => str_repeat(...$part);
        $json['long_sql'] = array_map(static fn (array $query): array => [...$query, 'raw' => implode('', array_map($repeat, $query['raw']))], $json['long_sql']);
        $json['long_messages'] = array_map(static fn (array $message): array => [...$message, 'raw' => implode('', array_map($repeat, $message['raw']))], $json['long_messages']);

        return new self(...$json);
    }
}
