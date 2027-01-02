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

    public const int MAX_SENT_BYTES = 1024;

    /** Key words that announce a secret, in English and in French. */
    public const string SECRETS = 'pass(?:word|wd|phrase)?|mot[ _-]?de[ _-]?passe|(?-i:(?<!\pL)mdp|Mdp|MDP)|pwd|secret(?:[ _-]?key)?|token|jeton|(?:api|access|private)[ _-]?key|clé|credential';

    /** Where a query names a column, in the words of MySQL and of MariaDB. */
    private const string PLACE = '(?:[a-z]++ (?:list|clause|statement|function)|SELECT|FROM|ON|WHERE|(?:GROUP|ORDER|PARTITION) BY|HAVING|INSERT INTO|VALUES|UPDATE|SET|RETURNING)';

    /**
     * What PHP and the databases quote in a fixed sentence, and which is the whole error: the name of a class, a
     * property, a table or a column. It is only kept when it has the shape of a name. A value that a query forgot to
     * quote, and that the database took for a column, has it too.
     */
    private const string NAMES = '~\b(?:(?:Class|Interface|Trait) "[\w\\\\]++" (?:not found|does not exist)|Undefined constant "[\w\\\\]++"(?![\pL\pN]|\s*+[=:])'
        .'|Attempt to (?:read|modify|assign|increment/decrement) property "\w++" on '
        .'|(?:column|table|relation) "(?:\?\.)?\w++" (?:of relation "\w++" )?(?:does not exist|violates not-null constraint)|column reference "\w++" is ambiguous'
        .'|Unknown column \'(?:\w++\.)?\w++\' in \''.self::PLACE.'\'(?![\pL\pN]|\s*+=)|Column \'(?:\w++\.)?\w++\' (?:cannot be null|in '.self::PLACE.' is ambiguous)'
        .'|Table \'(?:\?\.)?[\w-]++\' doesn\'t exist|(?:Data too long|Data truncated|Out of range value) for column \'\w++\' at row |Field \'\w++\' doesn\'t have a default value)~u';

    /** Stand for the quotes of these sentences while the others are masked. Unicode promises that they are never characters. */
    private const array KEPT_QUOTES = ['"' => "\u{FDD1}", "'" => "\u{FDD2}"];

    /** The database of a table, before its name: some applications create one for each customer. */
    private const string DATABASE = '~\b(?:Table \'|relation ")\K[\w-]++(?=\.[\w-]++(?:\' doesn\'t|" does not) exist)~u';

    /**
     * A database copies a value between quotes without escaping those that it holds. PostgreSQL ends its message with
     * the value, after a colon. The others write apostrophes: all is masked from the first one to the last one before a
     * parenthesis, or to the end when others follow. What the application wrote before the error and a refused
     * connection (class 08) hold no such value.
     */
    private const string DATABASE_QUOTES = '~(?:SQLSTATE\[08.*+|^.*?(?=SQLSTATE\[))(*SKIP)(*F)'
        .'|(?<=:\s)["«»“„].*+|(?<![\pL\pN])\'(?:(?>[^(]*\'(?![\pL\pN]))(?!.*\'(?![\pL\pN]))|.*+)~su';

    /**
     * Without an end, everything that follows is masked. An apostrophe inside a word does not open a quote, except after
     * the scripts that have neither upper nor lower case: they put no space there.
     */
    private const string QUOTES = '(["`])(?:\\\\.|[^\\\\])*?(?:\1(?![\pL\pN])|\\\\?\z)|(?<![\p{Lu}\p{Ll}\pN])\'(?:\\\\.|[^\\\\])*?(?:\'(?![\pL\pN])|\\\\?\z)|[«“„‘].*?(?:[»”“’](?![\pL\pN])|\z)|「.*?(?:」|\z)|『.*?(?:』|\z)';

    /** What the errors and the lines of the log hide in the same way, once the quotes are gone. */
    private const array ADDRESSES_AND_SECRETS = [
        // An address with an account, then the path and the parameters of any other. Some languages put no space before it.
        '~(?<![a-z\d+.-])([a-z\d+.-]++://)\S*@\S*~iu' => '$1'.self::MASKED,
        '~(?<![a-z\d+.-])([a-z\d+.-]++://[^\s/?#]++)[/?#]\S*~iu' => '$1/?',
        '~%40~' => '@',
        '~[^\s<>()\[\],;:=@]++(?:@[\pL\pN.-]+\.\pL{2,}|(*SKIP)(*F))~u' => '[email]',
        // An account and its password without a scheme, as some drivers write them.
        '~(?<=[\pL\pN_.-]):(?![/:])(?:(?:[^\s@]{0,256}+@)+(?=[\w(\[/])|(?:[^\s@]{0,256}+@)++(*SKIP)(*F))~u' => ':?@',
        // A header goes to the end of its line, and a value of print_r() to the next key.
        '~((?:authorization|cookie)s?\s*+(?:=>|[:=]))[^\r\n]++~iu' => '$1 ?',
        '~(*BSR_ANYCRLF)(\]\s*+=>)(?!\R)(?:[^\[\r\n]++|\[(?!(?&key))|\R\s*+(?!\[(?&key)|[()]\h*+(?:\R|\z)))++(?(DEFINE)(?<key>[^\[\]\r\n]*+\]\s*+=>))~u' => '$1 ?',
        // A secret in an XML element, whose end may have been cut, then after its name.
        '~(<[\w:.-]*(?:'.self::SECRETS.')[^<>]*+>)(?:(?:[^<]++|<(?!/))++(?=</)|\S.*+)~isu' => '$1?',
        '~((?:'.self::SECRETS.')s?(?:[_-][\w-]{0,64}+)?\s*+(?:=>|[:=]))\s*+(?:(?:bearer|basic|digest)\s++)?\S++~iu' => '$1 ?',
        '~(?<![a-z\d_])(bearer|basic)\s++\S{8,}~iu' => '$1 ?',
        // JSON Web Tokens, then base64, whose end looks like the next pattern. A folder with an ordinary name is a path.
        '~\beyJ[\w-]+\.[\w.-]+~' => '[token]',
        '~(?<![\w+/])(?![A-Za-z\d+/]*?/[A-Z]?[a-z]{3,}/)(?=(?:[A-Za-z+/]*\d){2})(?=[A-Z\d+/]*[a-z])(?=[a-z\d+/]*[A-Z])[A-Za-z\d+/]{32,}+={0,2}~' => '[token]',
    ];

    /** Mixes of letters and digits, from this length. The name of a class has a capital letter on one side of its backslash. */
    private const string LONG_MIXES = '(?<![\w-])(?-i:(?<!\\\\)|(?![A-Z]))(?=[\w-]*\d)(?=[\w-]*[a-z])[\w-]{16,}+(?-i:(?!\\\\++[A-Z]))';

    /** IPv6, known by its "::" or its eight groups. A time or Class::method is not one. */
    private const string IPV6 = '~(?<![a-z\d_:])(?=[a-f:]*+\d)(?=[\da-f:]*?::|(?:[\da-f]{1,4}:){7})[\da-f:]++(?:(?:\.\d{1,3}){3})?(?:%\w++)?~iu';

    /**
     * "passwordConfirmation" and "password2", but not "TokenMismatchException" nor "TokenGuard::user". Last, as in
     * "PasswordReset: token: a" the other patterns must find the name of the value.
     */
    private const string JOINED_SECRETS = '~((?:'.self::SECRETS.')s?(?-i:(?=[A-Z\d?]))(?!\w{0,64}(?:::|(?:Exception|Error)\b))[\w?-]{0,64}+\s*+(?:=>|[:=]))\s*+\S++~iu';

    /** In this order: each pattern reads what the previous ones left. */
    private const array ERROR = [
        '~'.self::QUOTES.'~su' => '?',
        ...self::ADDRESSES_AND_SECRETS,
        '~(?<=[\pL\pN_\]])(\s*+=)(?![=>])\s*+[^\s,;&)]++~u' => '$1?',
        '~'.self::LONG_MIXES.'~iu' => '[token]',
        self::IPV6 => '?',
        // IPv4, phone numbers and long numbers, but not a SQL state nor the memory that PHP counts.
        '~(?:SQLSTATE\[|Allowed memory size of |tried to allocate )\d++(*SKIP)(*F)|(?<![A-Za-z\d_])\d{1,3}(?:\.\d{1,3}){3}(?![A-Za-z\d_])|\d(?:[\h./-]?\d){6,}|\d{5,}~u' => '?',
        self::JOINED_SECRETS => '$1 ?',
    ];

    /** What a line of the log keeps after "=". */
    private const string PLAIN_VALUE = '-?\d{1,8}(?:\.\d{1,4})?|true|false|null';

    private const string DATE = '(?<!\d)20\d{2}-\d{2}-\d{2}(?:[T\h]\d{2}:\d{2}(?::\d{2}(?:\.\d{1,9})?)?(?:Z|[+-]\d{2}:?\d{2})?)?(?!\d)';

    /** The number of an order or of an invoice: "ORD-290255" or "INV-2026-000123". */
    private const string REFERENCE = '(?<![\w-])[A-Z]{2,10}-(?:20\d{2}-)?\d{1,8}(?![\w-])';

    /** Alone in a text, what a line of the log keeps of it. */
    public const string PLAIN_TEXT = '~\A(?:-?\d{1,8}(?:\.\d{1,4})?|'.self::DATE.'|'.self::REFERENCE.')\z~';

    /** Where a key word starts: also at the end of "userPhone", even encoded. The "2" is for "2fa", and this is faster to know first. */
    private const string WORD = '(?=[\pL2])(?:(?<!\pL)|(?<=%5B))(?:(?<!\d)(?-i:[a-z][a-z\d]*+(?:[A-Z][a-z\d]*+)*?(?=[A-Z])))?';

    /** Key words that announce a private number, even a short one, also at the end of "userPhone". That of a record stays: "card_id". */
    public const string PRIVATE_NUMBERS = self::WORD.'(?:(?:t?otp|pin)(?:[ _-]?code)?|last[ _-]?(?:4|four)(?:[ _-]digits)?|cvv2?|cvc2?|csc|iban|account[ _-]?number|ssn|tel|t[ée]l[ée]phone|(?:cell)?phone|msisdn|whatsapp|mobile|portable|fax|card|carte|cb|passcode'
        .'|(?:verif(?:ication|y)|validation|activation|recovery|backup|sms|confirmation|security|login|access|auth|reset|one[ _-]?time|two[ _-]?factor|2fa|mfa)[ _-]?code|code[ _]de[ _](?:v[ée]rification|validation|s[ée]curit[ée]|confirmation|connexion)'
        .'|birth(?:day|[ _-]?date)?|dob|lat(?:itude)?|lng|lon(?:gitude)?|zip(?:code)?|postal(?:code)?|postcode)(?:s|numbers?)?(?!\pL|[ _-]?ids?(?!\pL))';

    /** What a form adds to the name of a field: "user[phone]", "otp[]", "phones.0", even encoded. */
    private const string INDEX = '(?:\]|%5D|\[\w{0,64}\]|%5B\w{0,64}%5D|\.\d{1,3}(?=\s*+[:=]))*+';

    /**
     * A list or an object, up to its end: in JSON, or as a language prints it, sometimes after its type, as in
     * "Some(1)", "map[a:1]" and "[]int{1}".
     */
    private const string GROUP = '(?<group>(?:array\s*|&?(?:\[[\w.]*\](?=[\w\[*{])|[\w.:*]){0,64}(?:\s?\{\}(?=[\[{(])|\s(?=\{))?)[\[{(](?:[^\[\](){}"\']++|"(?:\\\\.|[^"\\\\])*+"|\'(?:\\\\.|[^\'\\\\])*+\'|["\']|(?&group))*+(?:[\])}]|\z))';

    /** A line of the log is read to follow an order or a user: numbers up to eight digits stay. */
    private const array LINE = [
        // Several secrets under one name.
        '~(?:(?:'.self::SECRETS.')s?(?!\pL)|'.self::PRIVATE_NUMBERS.')(?:[_-](?!ids?\b)[\w-]{0,64}+)?'.self::INDEX.'[\\\\"\'`]{0,2}\]?\s*+(?:=>|[:=;])\s*+(?:a:\d++:)?\K'.self::GROUP.'~isu' => '?',
        // The name of a secret is about to disappear with its quotes, and its number would stay.
        '~(["\'`])[\w.\h-]{0,64}?(?:'.self::SECRETS.'|'.self::PRIVATE_NUMBERS.')[\w.\h-]{0,64}\1\]?\s*+(?:=>|[:=;])\s*+(?:int\(|i:|s:\d+:)?["\']?\K\d[\d.]*+~iu' => '?',
        '~(?:"\d{1,8}"|\'\d{1,8}\'|`\d{1,8}`)(?![\pL\pN])(*SKIP)(*F)|'.self::QUOTES.'~su' => '?',
        ...self::ADDRESSES_AND_SECRETS,
        '~(?-i:'.self::REFERENCE.')(*SKIP)(*F)|'.self::LONG_MIXES.'~iu' => '[token]',
        '~(?:'.self::PRIVATE_NUMBERS.'|'.self::WORD.'(?:'.self::SECRETS.')s?(?!\pL)|\bcode(?=\s(?:is|est)\s\d{4}))(?:[_-][\w-]{0,64}+)?'.self::INDEX.'(?:["\'`]?\s*+(?:=>|[:=#])|\s++(?:is|est|was|number|num[ée]ro|no|n°|ending|in)(?!\pL)){0,3}\s*+["\'`]?(?:(?:Some|Ok)?\(|&?\[){0,3}\K[+-]?\d(?:[\h./()-]{0,3}\d)*+~iu' => '?',
        // "OTP for user 5: 482913", then an element of XML, then the end of a card.
        '~(?:'.self::PRIVATE_NUMBERS.'|(?<!\pL)(?:'.self::SECRETS.')(?!\pL))\s++(?:for|to|of|sent|generated|pour|de|envoyé)\s[^:=\r\n]{0,80}?[\d?\])]\s?[:=]\s*+\K\d{3,8}(?!\d)~iu' => '?',
        '~<[\w:.-]{0,64}?'.self::PRIVATE_NUMBERS.'[^<>]*+>\s*+\K[^<\s][^<]*+~iu' => '?',
        '~(?:(?<![*•])[*•]{2,}+|(?<!\pL)[xX]{4,}+)[\h-]?\K\d{4}(?!\d)~u' => '?',
        '~(?<=[\pL\pN_\]?])(\s*+=)(?![=>])(?!\s*+(?:'.self::PLAIN_VALUE.')(?:[\s,;&)]|\.?(?:\s|\z)))\s*+[^\s,;&)]++~u' => '$1?',
        self::IPV6 => '?',
        // As in an error, except for what is short, and joined to no other number: the end of a phone number is short too.
        '~(?:SQLSTATE\[|Allowed memory size of |tried to allocate )\d++(*SKIP)(*F)|(?:'.self::DATE.'|'.self::REFERENCE.'|(?<![\d+])\d{1,8}(?:\.\d{1,4})?(?!\d|[\h./-]\d))(*SKIP)(*F)'
        .'|(?<![A-Za-z\d_])\d{1,3}(?:\.\d{1,3}){3}(?![A-Za-z\d_])|\d(?:[\h./-]?\d){6,}~u' => '?',
        self::JOINED_SECRETS => '$1 ?',
    ];

    /** @param string $text in UTF-8 */
    public static function mask(string $text): string
    {
        return self::replace(self::ERROR, $text);
    }

    /**
     * The message of an error, on one line.
     *
     * @param  string  $root  folder of the application, removed from the paths
     */
    public static function message(string $raw, string $root = ''): Text
    {
        return self::read(self::ERROR, $raw, $root);
    }

    /** A line of the log, which keeps the short numbers. */
    public static function logLine(string $raw, string $root = ''): Text
    {
        return self::read(self::LINE, $raw, $root);
    }

    /** The name of a queue, which may come from a customer. With Amazon SQS, it ends an address. */
    public static function queue(string $name): string
    {
        return self::mask(mb_scrub(basename($name), 'UTF-8'));
    }

    /** @param array<non-empty-string, string> $patterns */
    private static function read(array $patterns, string $raw, string $root): Text
    {
        $truncated = strlen($raw) > self::MAX_BYTES;
        $text = mb_scrub($truncated ? self::withoutCutWord($raw) : $raw, 'UTF-8');
        // An exception written as a text brings its stack, with arguments.
        $text = preg_replace('/\s*+\bStack trace:\s*+#0 .*+/s', '', $text) ?? self::MASKED;
        // The application may have copied the message of Laravel in its own exception.
        $text = preg_replace('/\s*+\((?:Connection|SQL): .*+/s', '', $text) ?? self::MASKED;
        if (strpbrk($text, '"\'') !== false) {
            $text = preg_replace(self::DATABASE, '?', $text) ?? self::MASKED;
            $text = preg_replace_callback(self::NAMES, static fn (array $sentence): string => strtr($sentence[0], self::KEPT_QUOTES), $text) ?? self::MASKED;
        }
        if (str_contains($text, 'An exception occurred ')) {
            // Doctrine copies the message of the driver, which only PDO begins with this code. HY000 is any error.
            $text = preg_replace(['~\bSQLSTATE \[~', '~\b(An exception occurred (?:while executing a query|in the driver): )(?!SQLSTATE\[)~'], ['SQLSTATE[', '$1SQLSTATE[HY000]: '], $text) ?? self::MASKED;
        }
        if (str_contains($text, 'SQLSTATE[')) {
            $text = preg_replace(self::DATABASE_QUOTES, '?', $text) ?? self::MASKED;
            // The parentheses and the next lines quote values or the whole query.
            $text = substr($text, 0, strcspn($text, "(\r\n"));
        }
        $text = preg_replace([
            // The response of another service, copied by the Http client of Laravel, on the next line, or by Guzzle.
            '~(returned status code \d{3}(?=:\R)|resulted in a `[^`]*+` response):\s.*+~s',
            // A command and all that it printed, copied by Symfony and Laravel.
            '~\bThe (command|process) ".*"(?= failed\.\s| exceeded the )~s',
            '~\s++(?:Working directory: [^\r\n]*+\s++)?(?:Error )?Output:\R=+\R.*+~s',
            // Values that nothing quotes: a date for PHP, a key for Eloquent and Doctrine, a file for PHP and Flysystem.
            // Those of Laravel stay: the folder that refuses to be written is the whole error.
            '~(Failed to parse time string )\(.*\)(?= at position)~s',
            '~(No query results for model \[[^\]]++\] ).++~s',
            '~(Entity of type \'[^\']++\' for IDs ).*(?= was not found)~s',
            // The path that a class of PHP cannot open comes after its name, unlike the values of the application. A copy of
            // a file often ends with "(1)".
            '~(?:(?<![:>])\b|(?<=[:>])(?=\w++(?&path): Failed to open ))((?!include|require)[a-z_]++(?:File)?)(?=\([^()\r\n]*/)(?!\([^()\r\n]*/(?:storage/(?:logs|framework/(?:views|cache))|bootstrap/cache)/)(?<path>\((?:[^()\r\n]++|\([^()\r\n]*+\))*+\))(?=: )~',
            '~( (?:at|from) location: | located at: |Unable to check existence for: |Unable to (?:copy|move) file from |(?:Path traversal|Corrupted path) detected: )(?:[^\r\n]*(?=\.\s)|[^\r\n]++)~',
            // PHP quotes the calling file, which is source code here. Nothing marks its end.
            '~(?<![\w-])[\w-]*closure://.*+~is',
        ], ['$1', 'The $1 ?', '', '$1(?)', '$1?', '$1?', '$1(?)', '$1?', '[code]'], $text) ?? self::MASKED;
        $folder = rtrim($root, '/');
        $text = $folder === '' ? $text : str_replace($folder.'/', '', $text);
        $line = Text::line(str_replace(array_values(self::KEPT_QUOTES), array_keys(self::KEPT_QUOTES), self::replace($patterns, $text)), self::MAX_SENT_BYTES);

        return new Text(trim($line->value), $line->truncated || $truncated);
    }

    /**
     * What is read of a long message, without its last word, which the cut may have left unrecognizable: half of an
     * email looks like a name.
     */
    private static function withoutCutWord(string $raw): string
    {
        return preg_match('~^.*[ \t\r\n]~s', substr($raw, 0, self::MAX_BYTES), $read) === 1 ? $read[0] : self::MASKED;
    }

    /** @param array<non-empty-string, string> $patterns */
    private static function replace(array $patterns, string $text): string
    {
        return preg_replace(array_keys($patterns), array_values($patterns), $text) ?? self::MASKED;
    }
}
