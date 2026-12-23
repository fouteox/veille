<?php

declare(strict_types=1);

namespace Veille\Masking;

/**
 * A free text may hold anything. What can be recognized as data is masked, which leaves out a name written
 * without quotes: the "mask_messages" setting exists for that.
 */
final class MessageMasker
{
    /** Bytes of a message that are read, far more than what is sent. */
    public const int MAX_BYTES = 8192;

    public const string MASKED = '[masked]';

    private const int MAX_SENT_BYTES = 1024;

    /** Key words that announce a secret, in English and in French. */
    private const string SECRETS = 'pass(?:word|wd|phrase)?|mot de passe|pwd|secret|token|jeton|api[ _-]?key|clé|credential';

    /** In this order: each pattern reads what the previous ones left. */
    private const array PATTERNS = [
        // Quotes. An apostrophe inside a word does not open one. Without an end, everything that follows is masked.
        '~(["`])(?:\\\\.|[^\\\\])*?(?:\1(?![\pL\pN])|\z)|(?<![\pL\pN])\'(?:\\\\.|[^\\\\])*?(?:\'(?![\pL\pN])|\z)|[«“„‘].*?(?:[»”“’](?![\pL\pN])|\z)~su' => '?',
        // An address with an account, then the path and the parameters of any other.
        '~\b([a-z][a-z\d+.-]*+://)\S*@\S*~iu' => '$1'.self::MASKED,
        '~\b([a-z][a-z\d+.-]*+://[^\s/?#]++)[/?#]\S*~iu' => '$1/?',
        '~%40~' => '@',
        '~[^\s<>()\[\],;:=@]++@[\pL\pN.-]+\.\pL{2,}~u' => '[email]',
        // A header goes to the end of its line, and a value of print_r() to the next key.
        '~((?:authorization|cookie)s?\s*+(?:=>|[:=]))[^\r\n]++~iu' => '$1 ?',
        '~(\]\s*+=>)[^\[)\r\n]++~u' => '$1 ?',
        '~((?:'.self::SECRETS.')s?\s*+(?:=>|[:=]))\s*+(?:(?:bearer|basic|digest)\s++)?\S++~iu' => '$1 ?',
        '~\b(bearer|basic)\s++\S{8,}~iu' => '$1 ?',
        // JSON Web Tokens, then base64, whose end looks like the next pattern. A folder with an ordinary name is a path.
        '~\beyJ[\w-]+\.[\w.-]+~' => '[token]',
        '~(?<![\w+/])(?![A-Za-z\d+/]*?/[A-Z]?[a-z]{3,}/)(?=(?:[A-Za-z+/]*\d){2})(?=[A-Z\d+/]*[a-z])(?=[a-z\d+/]*[A-Z])[A-Za-z\d+/]{32,}+={0,2}~' => '[token]',
        '~(?<=[\pL\pN_\]])(\s*+=)(?![=>])\s*+[^\s,;&)]++~u' => '$1?',
        // Long mixes of letters and digits.
        '~(?<![\w\\\\-])(?=[\w-]*\d)(?=[\w-]*[a-z])[\w-]{16,}+(?!\\\\)~iu' => '[token]',
        // IPv6, known by its "::" or its eight groups. A time or Class::method is not one.
        '~(?<![\w:])(?=[a-f:]*+\d)(?=[\da-f:]*?::|(?:[\da-f]{1,4}:){7})[\da-f:]++(?:(?:\.\d{1,3}){3})?(?:%\w++)?~iu' => '?',
        // IPv4, phone numbers and long numbers.
        '~\b\d{1,3}(?:\.\d{1,3}){3}\b|\d(?:[\h./-]?\d){6,}|(?<!SQLSTATE\[)\d{5,}~u' => '?',
    ];

    /** @param string $text in UTF-8 */
    public static function mask(string $text): string
    {
        return preg_replace(array_keys(self::PATTERNS), array_values(self::PATTERNS), $text) ?? self::MASKED;
    }

    /**
     * The message of an error, on one line.
     *
     * @param  string  $root  folder of the application, removed from the paths
     */
    public static function message(string $raw, string $root = ''): Text
    {
        $text = mb_scrub(substr($raw, 0, self::MAX_BYTES), 'UTF-8');
        // An exception written as a text brings its stack, with arguments.
        $text = preg_replace('/\s*+\bStack trace:\s*+#0 .*+/s', '', $text) ?? self::MASKED;
        if (str_contains($text, 'SQLSTATE[')) {
            // The parentheses and the next lines quote values or the whole query.
            $text = substr($text, 0, strcspn($text, "(\r\n"));
        }
        $text = preg_replace([
            // The response of another service, copied by the Http client of Laravel, on the next line, or by Guzzle.
            '~(returned status code \d{3}(?=:\R)|resulted in a `[^`]*+` response):\s.*+~s',
            // A command and all that it printed, copied by Symfony and Laravel.
            '~\bThe (command|process) ".*"(?= failed\.\s| exceeded the )~s',
            '~\s++(?:Working directory: [^\r\n]*+\s++)?(?:Error )?Output:\R=+\R.*+~s',
            // Values that nothing quotes: a date for PHP, a key for Eloquent, a file for PHP and Flysystem.
            // Those of Laravel stay: the folder that refuses to be written is the whole error.
            '~(Failed to parse time string )\(.*\)(?= at position)~s',
            '~(No query results for model \[[^\]]++\] ).++~s',
            // The path that a class of PHP cannot open comes after its name, unlike the values of the application. A copy of
            // a file often ends with "(1)".
            '~(?:(?<![:>])\b|(?<=[:>])(?=\w++(?&path): Failed to open ))((?!include|require)[a-z_]++(?:File)?)(?=\([^()\r\n]*/)(?!\([^()\r\n]*/(?:storage/(?:logs|framework/(?:views|cache))|bootstrap/cache)/)(?<path>\((?:[^()\r\n]++|\([^()\r\n]*+\))*+\))(?=: )~',
            '~( at location: )[^\r\n]*?(?=\.(?:\s|\z))~',
            // PHP quotes the calling file, which is source code here. Nothing marks its end.
            '~[\w-]*closure://.*+~is',
            // The application may have copied the message of Laravel in its own exception.
            '/\s*+\((?:Connection|SQL): .*+/s',
        ], ['$1', 'The $1 ?', '', '$1(?)', '$1?', '$1(?)', '$1?', '[code]', ''], $text) ?? self::MASKED;
        $folder = rtrim($root, '/');
        $text = $folder === '' ? $text : str_replace($folder.'/', '', $text);
        $line = Text::line(self::mask($text), self::MAX_SENT_BYTES);

        return new Text(trim($line->value), $line->truncated || strlen($raw) > self::MAX_BYTES);
    }

    /** The name of a queue, which may come from a customer. With Amazon SQS, it ends an address. */
    public static function queue(string $name): string
    {
        return self::mask(mb_scrub(basename($name), 'UTF-8'));
    }
}
