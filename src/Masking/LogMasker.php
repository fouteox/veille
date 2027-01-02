<?php

declare(strict_types=1);

namespace Veille\Masking;

use BackedEnum;
use DateTimeImmutable;
use DateTimeInterface;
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

    /** Names of keys that a developer writes. Any other one may be a value: an address, a long number, a token. */
    private const string KEY = '~\A(?!.*(?:\d{9}|::)|(?=(?:\D*+\d){4}).{16})(?:[a-z_][\w.:-]{0,63}|\d{1,8})\z~iD';

    /** Stands for the JSON while the text around it is masked. Unicode promises that it is never a character. */
    private const string PLACE = "[\u{FDD0}]";

    /** How many tokens a language model or a limit counts, which says nothing of a token. */
    private const string TOKEN_COUNT = '(?:.*_)?tokens?_(?:count|limit|usage)\z'
        .'|(?:(?:total|max|min|input|output|prompt|completion|cached|reasoning|remaining)_)+tokens\z|tokens_used\z';

    private const string SECRET_KEY = '~\A(?!'.self::TOKEN_COUNT.')'
        .'.*(?:'.MessageMasker::SECRETS.'|authorization|cookie|session|signature|csrf|'.MessageMasker::PRIVATE_NUMBERS.')~iu';

    /** @var array<string, bool> by name: a loop writes the same ones in each line */
    private static array $secretPlaceholders = [];

    /** What comes before JSON. */
    private const string LONG_JSON = '~\A(?>.*?(?=\{\s*+"|\[\s*+[\[{"]))~s';

    /** Everything from the first brace, or bracket before a text or a brace, to the last one. */
    private const string JSON = '~\A(?<before>(?>.*?(?=\{\s*+"|\[\s*+[\[{"])))(?<json>(?:\{\s*+"|\[\s*+[\[{"]).*[}\]])(?<after>[^}\]]*+)\z~s';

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

    /**
     * The message with its "{placeholders}", as the PSR-3 standard names them, replaced by the values of the context.
     *
     * @param  array<array-key, mixed>  $context
     */
    public static function fill(string $message, array $context): string
    {
        if (! str_contains($message, '{')) {
            return $message;
        }

        return preg_replace_callback('~\{([\w.]+)\}~', static fn (array $match): string => match (true) {
            ! array_key_exists($match[1], $context) => $match[0],
            self::$secretPlaceholders[$match[1]] ??= self::isSecret($match[1]) || self::isSecretInside($match[1]) => '?',
            default => self::value($context[$match[1]]),
        }, $message) ?? $message;
    }

    /** @param array<array-key, mixed> $context */
    public static function context(array $context): string
    {
        $pairs = [];
        self::collect($context, '', self::MAX_DEPTH, $pairs);

        return implode(' ', $pairs);
    }

    /** JSON in a message is read as a context: quotes would hide the names of its keys. In a long message, it may be cut anywhere, and so is what follows. */
    private static function message(string $message, string $root): Text
    {
        if (strlen($message) > MessageMasker::MAX_BYTES && preg_match(self::LONG_JSON, $message, $before) === 1) {
            return new Text(str_replace(self::PLACE, '{?}', MessageMasker::logLine($before[0].self::PLACE, $root)->value), true);
        }
        $values = str_contains($message, '"') && preg_match(self::JSON, $message, $parts) === 1 ? json_decode($parts['json'], true) : null;
        if (! is_array($values)) {
            return MessageMasker::logLine($message, $root);
        }
        // In one piece: what comes before may announce a secret, or open a quote, that ends after.
        $around = MessageMasker::logLine($parts['before'].self::PLACE.$parts['after'], $root);
        $line = Text::line(str_replace(self::PLACE, '{'.self::context($values).'}', $around->value), MessageMasker::MAX_SENT_BYTES);

        return new Text($line->value, $around->truncated || $line->truncated);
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
            $isSecret = self::isSecret((string) $key) || self::isSecretInside($parent.$key);
            if (is_array($value) && ! $isSecret && $value !== [] && $depth > 1) {
                self::collect($value, $name.'.', $depth - 1, $pairs);
            } else {
                $pairs[] = $name.'='.($isSecret ? '?' : self::value($value));
            }
        }
    }

    private static function isSecret(string $key): bool
    {
        // "resetToken" has two words, as "reset_token". A name that cannot be read, in another encoding, may announce one.
        return preg_match(self::SECRET_KEY, preg_replace('~(?<=[a-z\d])(?=[A-Z])~', '_', $key) ?? '') !== 0;
    }

    /** "verification.code" and "verification.0.code" are secrets, not "code". How many tokens "usage.input_tokens" counts says nothing. */
    private static function isSecretInside(string $path): bool
    {
        return str_contains($path, '.') && stripos($path, 'token') === false && self::isSecret(preg_replace('~\.(?:\d+\.)*~', '_', $path) ?? '');
    }

    private static function value(mixed $value): string
    {
        return match (true) {
            $value === null => 'null',
            is_bool($value) => $value ? 'true' : 'false',
            // PHP warns when it writes one that is not a number, and Laravel makes an exception of it.
            is_float($value) => is_nan($value) ? '?' : self::plain((string) round($value, 4)),
            is_int($value), is_string($value) => self::plain((string) $value),
            $value === [] => '[]',
            $value instanceof BackedEnum => (string) $value->value,
            $value instanceof UnitEnum => $value->name,
            // Not its own method, which the application may have changed.
            $value instanceof DateTimeInterface => DateTimeImmutable::createFromInterface($value)->format(DATE_ATOM),
            // Not getKey(), which runs the code of the application, and may throw.
            $value instanceof Model => self::shortName($value).'('.self::recordKey($value).')',
            is_object($value) => self::shortName($value),
            default => '?',
        };
    }

    /** Some applications name several columns, or none, where Laravel expects one. */
    private static function recordKey(Model $record): string
    {
        $attributes = $record->getAttributes();

        return implode(',', array_map(static fn (string $name): string => self::isSecret($name) ? '?' : self::value($attributes[$name] ?? null), (array) $record->getKeyName()));
    }

    private static function plain(string $value): string
    {
        return preg_match(MessageMasker::PLAIN_TEXT, $value) === 1 ? $value : '?';
    }

    private static function shortName(object $value): string
    {
        return array_last(explode('\\', StackFormatter::className($value::class)));
    }
}
