<?php

declare(strict_types=1);

namespace Veille\Masking;

/**
 * Keeps the tables, columns and functions of a query, and replaces its values with "?".
 *
 * SQL formatters and parsers for PHP read one dialect and let the others through: a value quoted the way of
 * PostgreSQL or SQL Server would be sent as a name. A query that this class cannot read is masked as a whole.
 */
final class SqlMasker
{
    /** Bytes of SQL that are read. The rest is cut. */
    public const int MAX_BYTES = 16_384;

    private const string MASKED = '[masked SQL]';

    private const string LIST = '\((?:\s*+[+-]?\?\s*+,?)++\)';

    private const string LISTS = '~'.self::LIST.'(?:\s*+,\s*+'.self::LIST.')*+~';

    /** What is left of a list that was cut: after another list, or the first one. */
    private const array CUT_LISTS = ['~(?<=\(\?\))\s*+,\s*+(?:\([\s?,+-]*+)?\z~', '~\([\s?,+-]*+\z~'];

    private const int MAX_CACHED_QUERIES = 512;

    private const int MAX_CACHED_BYTES = 2048;

    /** @var array<string, Text> a long-lived worker sees the same queries again and again */
    private static array $masked = [];

    /** @var array<string, string> lexer by driver */
    private static array $lexers = [];

    public static function mask(string $sql, string $driver = ''): Text
    {
        $cacheKey = $driver."\0".$sql;
        if (isset(self::$masked[$cacheKey])) {
            return self::$masked[$cacheKey];
        }
        $truncated = strlen($sql) > self::MAX_BYTES;
        $template = self::template($truncated ? substr($sql, 0, self::MAX_BYTES) : $sql, $driver, $truncated);
        $text = new Text($template ?? self::MASKED, $truncated);
        if (strlen($sql) <= self::MAX_CACHED_BYTES) {
            self::$masked = count(self::$masked) < self::MAX_CACHED_QUERIES ? self::$masked : [];
            self::$masked[$cacheKey] = $text;
        }

        return $text;
    }

    /** @return ?string null when the query cannot be read */
    private static function template(string $sql, string $driver, bool $truncated): ?string
    {
        $broken = false;
        $lexer = self::$lexers[$driver.($truncated ? ' truncated' : '')] ??= self::lexer($driver, $truncated);
        $template = preg_replace_callback($lexer, static function (array $match) use (&$broken): string {
            $broken = $broken || isset($match['broken']);

            return isset($match['value']) ? '?' : ' ';
        }, $sql, flags: PREG_UNMATCHED_AS_NULL);
        if ($template === null || $broken) {
            return null;
        }
        if ($driver === 'sqlite') {
            $template = self::maskSqliteStrings($template);
        }
        $template = trim(self::mergeLists($template, $truncated));

        return $template === '' ? null : $template;
    }

    /** A list, or a block of rows, gives the same template whatever its length. */
    private static function mergeLists(string $template, bool $truncated): string
    {
        $template = preg_replace([self::LISTS, '~ {2,}~'], ['(?)', ' '], $template) ?? '';

        return $truncated ? preg_replace(self::CUT_LISTS, ['', '(?)'], $template) ?? '' : $template;
    }

    /** Quotes and comments change meaning from one engine to another. */
    private static function lexer(string $driver, bool $truncated): string
    {
        $mysql = $driver === 'mysql' || $driver === 'mariadb';
        $postgres = $driver === 'pgsql';
        $known = $mysql || $postgres || $driver === 'sqlite' || $driver === 'sqlsrv';
        $plain = static fn (string $quote): string => "$quote(?:[^$quote]++|$quote$quote)*+$quote";
        $escaped = static fn (string $quote): string => "$quote(?:[^$quote\\\\]++|$quote$quote|\\\\.)*+$quote";
        // With an unknown engine, a backslash makes the end of a string ambiguous.
        $strict = static fn (string $quote): string => "$quote(?:[^$quote\\\\]++|$quote$quote)*+$quote";
        $string = $mysql ? $escaped : ($known ? $plain : $strict);
        $letter = '[\w$\x80-\xff]';
        $dollarTag = '(?<!'.$letter.')\$(?:[a-z_\x80-\xff][\w\x80-\xff]*+)?\$';

        // A string glued to a word is an apostrophe that was not escaped: nobody knows any more what is a value.
        $end = "(?!$letter)";

        $values = [
            ...($postgres ? ["(?<!$letter)E".$escaped("'").$end, '(?<!'.$letter.')(?<tag>'.$dollarTag.').*?(?-i:\k<tag>)', '\$\d++'] : []),
            "(?:(?<!$letter)(?:[BNX]|U&))?".$string("'").$end,
            $mysql || ! $known ? $string('"').$end : $plain('"'),
            // Beyond the characters or the length of a name.
            $plain('`'),
            ...($driver === 'sqlsrv' ? ['\[(?:[^\]]++|\]\])*+\]'] : []),
            ...($driver === 'sqlite' ? ['\[[^\]]*+\]'] : []),
            // Amounts of SQL Server: $12, £12 or €12, and the other signs of these two ranges.
            ...($driver === 'sqlsrv' || ! $known ? ["(?<!$letter)(?:\\$|\xc2[\xa2-\xa5]|\xe2\x82[\xa0-\xbf])\s*+-?\d[\d.]*+"] : []),
            // Numbers and named parameters, never the digits of a name.
            "(?<!$letter)\\.?\\d[\\w.]*+(?:(?<=e)[+-]\\d++)?",
            '(?<![:\w]):[a-z_]\w*+',
            '(?<![\\w$.])(?:true|false)(?![\\w$.(])',
        ];
        // Beyond these characters or 128 bytes, it is no longer a name, and it is masked as a value.
        $name = '[\w$ .:\x80-\xff-]{1,128}+';
        $names = [
            '`'.$name.'`(?!`)',
            ...($mysql || ! $known ? [] : ['"'.$name.'"(?!")']),
            ...($driver === 'sqlsrv' || $driver === 'sqlite' ? ['\['.$name.'\](?!\])'] : []),
        ];
        $comments = [
            '--[^\r\n]*+',
            $postgres || $driver === 'sqlsrv' ? '(?<nested>/\*(?:[^*/]++|\*(?!/)|/(?!\*)|(?&nested))*+\*/)' : '/\*.*?\*/',
            ...($mysql || ! $known ? ['\#[^\r\n]*+'] : []),
        ];
        if ($truncated) {
            // The last string or comment may have lost its end.
            array_push($values, '[\'"`].*+\z', ...($postgres ? [$dollarTag.'.*+\z', "(?<!$letter)E'.*+\z"] : []));
            $comments[] = '/\*.*+\z';
        }

        // Names and single spaces stay as they are: skipping them saves a call to PHP for each one.
        return '~(?:'.implode('|', $names).')(*SKIP)(*F)'
            .'|(?<value>'.implode('|', $values).')'
            .'|(?:'.implode('|', $comments).'|[^\S ]\s*+| \s++)'
            .'|(?<broken>(?:[\'"`\\\\]|/\*|\*/'.($postgres || ! $known ? '|'.$dollarTag : '').($postgres ? "|(?<!$letter)E'" : '').').*+)~is';
    }

    /**
     * SQLite reads an unknown name between double quotes as a string. Without the schema, nothing tells
     * [select "name" from t] from [select "value" from t]. So only the places where Laravel never writes
     * a name are masked: after an operator, among several arguments, without FROM.
     */
    private static function maskSqliteStrings(string $template): string
    {
        // The names around a dot are skipped whole: a quote that closes one would seem to open a string.
        $names = '(?:"[^"]*+"\s*+\.\s*+)++(?:"[^"]*+")?|\.\s*+"[^"]*+"';
        $mask = static fn (string $part): string => preg_replace('~(?:'.$names.')(*SKIP)(*F)|"[^"]*+"~', '?', $part) ?? '?';
        if (preg_match('~^\s*+select\b(?!.*\bfrom\b)~is', $template) === 1) {
            return $mask($template);
        }
        $places = [
            '(?:[=<>|+*/%-]|\b(?:like|glob|match|regexp|escape|is|not|between|then|else))\s*+"[^"]*+"(?!\s*+\.)',
            '\bin\s*+\(\s*+"[^()]*+\)',
            '\b(?!(?:in|key|unique|index|on|over|exists|as)\b)[a-z_]\w*+\([^(),]*+,[^()]*+\)',
            '(?:\.\s*+)?"[^"]*+"(?=\s*+\|\|)',
            '\bvalues\b.*?(?=\breturning\b|\bon\s++conflict\b|\z)',
            // Any other name is skipped whole: nothing may start inside it.
            '"[^"]*+"(*SKIP)(*F)',
        ];

        return preg_replace_callback('~'.implode('|', $places).'~is', static fn (array $match): string => $mask($match[0]), $template) ?? '?';
    }
}
