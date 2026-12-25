<?php

declare(strict_types=1);

namespace Veille\Masking;

use BackedEnum;
use Illuminate\Database\Eloquent\Model;
use Throwable;
use UnitEnum;

/**
 * A line of the log, as it is sent: its message, then its context as "key=value". The numbers that lead to an order or
 * a user stay. Any other text of the context becomes "?": nothing tells a status from the name of a customer.
 */
final class LogMasker
{
    private const int MAX_PAIRS = 50;

    private const int MAX_DEPTH = 5;

    /** Names of keys that a developer writes. Any other one may be a value, such as an address. */
    private const string KEY = '~\A(?:[a-z_][\w.:-]{0,63}|\d{1,8})\z~iD';

    /** Counts of tokens say nothing of the tokens. */
    private const string SECRET_KEY = '~\A(?!.*tokens(?:\z|_)|(?:.*_)?token_(?:count|limit|usage)\z)'
        .'.*(?:'.MessageMasker::SECRETS.'|authorization|cookie|session|signature|csrf|'.MessageMasker::PRIVATE_NUMBERS.')~iu';

    /** Everything from the first brace, or bracket before a text or a brace, to the last one. */
    private const string JSON = '~\A(?<before>[^{\[]*+)(?<json>(?:\{\s*+"|\[\s*+[\[{"]).*[}\]])(?<after>[^}\]]*+)\z~s';

    /**
     * @param  string  $context  what context() gave when the line was written
     * @param  string  $root  folder of the application, removed from the paths
     */
    public static function line(string $message, string $context = '', string $root = ''): Text
    {
        $masked = self::message($message, $root);
        if ($context === '') {
            return $masked;
        }
        $line = Text::line(ltrim($masked->value.' '.$context), MessageMasker::MAX_SENT_BYTES);

        return new Text($line->value, $masked->truncated || $line->truncated);
    }

    /** @param array<array-key, mixed> $context */
    public static function context(array $context): string
    {
        $pairs = [];
        self::collect($context, '', self::MAX_DEPTH, $pairs);

        return implode(' ', $pairs);
    }

    /** JSON in a message is read as a context: quotes would hide the names of its keys. */
    private static function message(string $message, string $root): Text
    {
        $isRead = str_contains($message, '"') && preg_match(self::JSON, $message, $parts) === 1;
        $values = $isRead ? json_decode($parts['json'], true, flags: JSON_BIGINT_AS_STRING) : null;
        if (! $isRead || ! is_array($values)) {
            return MessageMasker::logLine($message, $root);
        }
        [$before, $after] = array_map(static fn (string $part): Text => MessageMasker::logLine($part, $root), [$parts['before'], $parts['after']]);
        $line = Text::line(trim("$before->value {".self::context($values)."} $after->value"), MessageMasker::MAX_SENT_BYTES);

        return new Text($line->value, $before->truncated || $after->truncated || $line->truncated);
    }

    /**
     * @param  array<array-key, mixed>  $values
     * @param  list<string>  $pairs
     */
    private static function collect(array $values, string $parent, int $depth, array &$pairs): void
    {
        foreach ($values as $key => $value) {
            if (count($pairs) >= self::MAX_PAIRS) {
                return;
            }
            // Laravel puts there the exception that is reported, which has its own page.
            if ($value instanceof Throwable) {
                continue;
            }
            $name = $parent.(preg_match(self::KEY, (string) $key) === 1 ? $key : '?');
            $isSecret = preg_match(self::SECRET_KEY, preg_replace('~(?<=[a-z\d])(?=[A-Z])~', '_', (string) $key) ?? '') === 1;
            if (is_array($value) && ! $isSecret && $value !== [] && $depth > 1) {
                self::collect($value, $name.'.', $depth - 1, $pairs);
            } else {
                $pairs[] = $name.'='.($isSecret ? '?' : self::value($value));
            }
        }
    }

    private static function value(mixed $value): string
    {
        return match (true) {
            $value === null => 'null',
            is_bool($value) => $value ? 'true' : 'false',
            is_float($value) => self::plain((string) round($value, 4)),
            is_int($value), is_string($value) => self::plain((string) $value),
            $value === [] => '[]',
            $value instanceof BackedEnum => (string) $value->value,
            $value instanceof UnitEnum => $value->name,
            $value instanceof Model => self::shortName($value).'('.self::value($value->getKey()).')',
            is_object($value) => self::shortName($value),
            default => '?',
        };
    }

    private static function plain(string $value): string
    {
        return preg_match(MessageMasker::PLAIN_TEXT, $value) === 1 ? $value : '?';
    }

    private static function shortName(object $value): string
    {
        return class_basename(StackFormatter::className($value::class));
    }
}
