<?php

declare(strict_types=1);

namespace Veille\Masking;

use Illuminate\Support\Facades\Facade;
use Throwable;

/** An error, as it is sent: masked, with relative paths and without the arguments of the calls. */
final readonly class ErrorReport
{
    private const int MAX_CLASS = 255;

    private function __construct(
        public string $class,
        public string $message,
        public string $stack,
        public bool $truncated,
    ) {}

    public static function fromException(Throwable $error, string $root = '', bool $maskMessage = false): self
    {
        $class = Text::line(StackFormatter::className($error::class), self::MAX_CLASS);
        $message = $maskMessage ? new Text(MessageMasker::MASKED) : MessageMasker::message($error->getMessage(), $root);
        $stack = new StackFormatter($root)->exception($error);

        return new self($class->value, $message->value, $stack->value, $class->truncated || $message->truncated || $stack->truncated);
    }

    /**
     * An error logged without an exception, in the same form.
     *
     * @param  list<array{function: string, line?: int, file?: string, class?: string, type?: string, ...}>  $frames
     */
    public static function fromLog(string $level, string $message, array $frames, string $root = '', bool $maskMessage = false): self
    {
        $masked = $maskMessage ? new Text(MessageMasker::MASKED) : MessageMasker::message($message, $root);
        $stack = new StackFormatter($root)->calls(self::sinceLog($frames));

        return new self('Log::'.$level, $masked->value, $stack->value, $masked->truncated || $stack->truncated);
    }

    /**
     * The calls from where the application wrote to the log.
     *
     * @param  list<array{function: string, line?: int, file?: string, class?: string, type?: string, ...}>  $frames
     * @return list<array{function: string, line?: int, file?: string, class?: string, type?: string, ...}>
     */
    private static function sinceLog(array $frames): array
    {
        $inLog = static fn (array $frame): bool => preg_match('~^(Illuminate\\\\Log|Monolog)\\\\~', $frame['class'] ?? '') === 1 || ($frame['class'] ?? '') === Facade::class;
        $first = array_find_key($frames, $inLog) ?? 0;
        while (isset($frames[$first + 1]) && $inLog($frames[$first + 1])) {
            $first++;
        }

        return array_slice($frames, $first);
    }
}
