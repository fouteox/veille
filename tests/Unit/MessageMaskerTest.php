<?php

declare(strict_types=1);

use Illuminate\Database\Eloquent\ModelNotFoundException;
use Illuminate\Foundation\Auth\User;
use Illuminate\Process\Factory;
use Illuminate\Process\PendingProcess;
use Illuminate\Support\Facades\Date;
use League\Flysystem\Filesystem;
use League\Flysystem\Local\LocalFilesystemAdapter;
use Symfony\Component\Process\Exception\ProcessTimedOutException;
use Symfony\Component\Process\Process;
use Veille\Masking\MessageMasker;

test('a message loses what looks like data', function (string $raw, string $expected) {
    expect(MessageMasker::message($raw, '/srv/app')->value)->toBe($expected);
})->with(function () {
    foreach ([
        'Division by zero' => 'Division by zero',
        'Payment refused at step 3' => 'Payment refused at step 3',
        "The article doesn't exist" => "The article doesn't exist",
        'Class "App\Models\Usr" not found' => 'Class ? not found',
        "User 'O'Brien' can't log in" => "User ? can't log in",
        'Customer « Smith » unknown' => 'Customer ? unknown',
        "near 'secret and more" => 'near ?',
        'No account for john.smith+a@example.com.' => 'No account for [email].',
        'Not found: /users/john.smith%40example.com/100%25' => 'Not found: [email]/100%25',
        'No query results for model [App\Models\User] 1234567' => 'No query results for model [App\Models\User] ?',
        'Call to undefined method App\Oauth2\ServerRequest20Factory::make()' => 'Call to undefined method App\Oauth2\ServerRequest20Factory::make()',
        'Status 404 on port 8080' => 'Status 404 on port 8080',
        'Call from 06 12 34 56 78 at 10.0.0.5' => 'Call from ? at ?',
        'Authorization: Bearer abc.def' => 'Authorization: ?',
        'Refused bearer abcdefgh' => 'Refused bearer ?',
        'password=qwerty; user = bob' => 'password=? user =?',
        'password => qwerty, secret=>abc' => 'password => ? secret=> ?',
        'mot de passe : azerty, jeton: abc, clé=xyz' => 'mot de passe : ? jeton: ? clé=?',
        'Authorization: Token abcdef and the rest' => 'Authorization: ?',
        'Proxy-Authorization: Digest username=bob, realm=x' => 'Proxy-Authorization: ?',
        'HTTP_AUTHORIZATION: Sensitive Value' => 'HTTP_AUTHORIZATION: ?',
        'Cookies: sensitive value' => 'Cookies: ?',
        'HTTP_COOKIE => sensitive value' => 'HTTP_COOKIE => ?',
        "Cookie: a=b; c=d\nRefused" => 'Cookie: ? Refused',
        "Array\n(\n    [password] => two words\n    [name] => John Smith\n)\n" => 'Array (     [password] => ?     [name] => ? )',
        'Route App\A => App\B' => 'Route App\A => App\B',
        'Unreadable view (Connection: sqlite, Database: x, SQL: insert into t values (Smith))' => 'Unreadable view',
        "f(): Argument #1 (\$n) must be of type int, array given, called in laravel-serializable-closure://function () {\n \$a = Smith; f([]); } on line 4" => 'f(): Argument #1 ($n) must be of type int, array given, called in [code]',
        'Unreadable view (SQL: select * from t where a = Smith)' => 'Unreadable view',
        'user  =  alice, rôle   = admin' => 'user  =?, rôle   =?',
        'Invalid value "prefix\" private-value" given' => 'Invalid value ? given',
        "Invalid value 'prefix\\' private-value' given" => 'Invalid value ? given',
        'Refused by 2001:db8::1 then [2001:db8:abcd:1234::1]:443' => 'Refused by ? then [?]:443',
        'Refused by ::1, fe80::1%eth0, ::ffff:10.0.0.5 and 2001:db8:0:0:0:0:0:1.' => 'Refused by ?, ?, ? and ?.',
        'Failed at 10:20:30 in Ad::add() and Cafe::fee()' => 'Failed at 10:20:30 in Ad::add() and Cafe::fee()',
        'Identifier 3f2504e0-4f89-11d3-9a0c-0305e82c3301 expired' => 'Identifier [token] expired',
        'Session eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abc expired' => 'Session [token] expired',
        'Key Ct/VYK1ty8TQA+OmfoslguEwKo0Ya+TK205tUC5S refused' => 'Key [token] refused',
        'Key base64:W5uZVIl56caK/rfFz3s72xddf367qBCdvotN82QvC54= refused' => 'Key base64:[token] refused',
        'Refused in app/Http/Controllers/Api/V1/OrdersController.php' => 'Refused in app/Http/Controllers/Api/V1/OrdersController.php',
        'Unable to locate file in Vite manifest: resources/js/Pages/Admin2/Users/Index2.vue.' => 'Unable to locate file in Vite manifest: resources/js/Pages/Admin2/Users/Index2.vue.',
        'Rate::convert(EUR/USD): no rate for today' => 'Rate::convert(EUR/USD): no rate for today',
        'Payment returned status code 402: card declined' => 'Payment returned status code 402: card declined',
        'cURL error 28 for https://api.example.com/v1/customers/bob?key=x' => 'cURL error 28 for https://api.example.com/?',
        "HTTP request returned status code 422:\n<name>John Smith</name>\n(truncated...)\n" => 'HTTP request returned status code 422',
        "Client error: `POST https://api.example.com/customers` resulted in a `422 Unprocessable Content` response:\n<name>John Smith</name>" => 'Client error: ? resulted in a ? response',
        'redis://:pa55word@cache:6379 refused' => 'redis://[masked] refused',
        'File /srv/app/storage/a.csv is unreadable' => 'File storage/a.csv is unreadable',
        "SQLSTATE[23505]: Unique violation: 7 ERROR:  duplicate key\nDETAIL:  Key (email)=(bob) already exists." => 'SQLSTATE[23505]: Unique violation: 7 ERROR:  duplicate key',
        'SQLSTATE[42S02]: missing (Connection: mysql, SQL: select * from t where a = bob)' => 'SQLSTATE[42S02]: missing',
    ] as $raw => $expected) {
        yield [$raw, $expected];
    }
});

test('without a known root, no path is removed', function (string $root) {
    expect(MessageMasker::message('File /srv/app/a.csv is unreadable', $root)->value)->toBe('File /srv/app/a.csv is unreadable');
})->with(['', '/']);

test('a long message is cut between two characters', function (int $times) {
    $message = MessageMasker::message(str_repeat('é ', $times));
    expect($message->truncated)->toBeTrue();
    expect(strlen($message->value))->toBeLessThanOrEqual(1024);
    expect(mb_check_encoding($message->value, 'UTF-8'))->toBeTrue();
})->with([600, 5000]);

test('the name of a queue stays readable', function (string $raw, string $expected) {
    expect(MessageMasker::queue($raw))->toBe($expected);
})->with([
    ['emails.high', 'emails.high'],
    ['client-1234567', 'client-?'],
    ['customer@example.test', '[email]'],
    ['https://sqs.eu-west-3.amazonaws.com/123456789012/invoices', 'invoices'],
    ["a\xff", 'a?'],
]);

test('the real errors of PHP and of the libraries keep no value', function (Closure $fail, string $expected) {
    $message = '';
    set_error_handler(static fn (int $level, string $message) => throw new ErrorException($message));
    try {
        $fail();
    } catch (Throwable $error) {
        $message = $error->getMessage();
    } finally {
        restore_error_handler();
    }
    expect(MessageMasker::message($message)->value)->toBe($expected);
})->with([
    'the output of a command' => [
        fn () => new PendingProcess(new Factory)->run('echo "John Smith"; echo secret canary >&2; exit 3')->throw(),
        'The command ? failed.  Exit Code: 3',
    ],
    'a command that is too long' => [
        fn () => throw new ProcessTimedOutException(Process::fromShellCommandline('mysql -e "select 1" -psecret', timeout: 60), ProcessTimedOutException::TYPE_GENERAL),
        'The process ? exceeded the timeout of 60 seconds.',
    ],
    'a date' => [
        fn () => Date::parse('John Smith'),
        'Could not parse ?: Failed to parse time string (?) at position 0 (J): The timezone could not be found in the database',
    ],
    'a record' => [
        fn () => throw new ModelNotFoundException()->setModel(User::class, ['john-smith', 42]),
        'No query results for model [Illuminate\Foundation\Auth\User] ?',
    ],
    'a stored file' => [
        fn () => new Filesystem(new LocalFilesystemAdapter('/nowhere', lazyRootCreation: true))->fileSize('invoices/john-smith.pdf'),
        'Unable to retrieve the file_size for file at location: ?.',
    ],
]);

test('PHP 8.4 and 8.5 name the file that a function cannot read', function () {
    expect(MessageMasker::message('unlink(/srv/files/john smith.pdf): No such file or directory')->value)->toBe('unlink(?): No such file or directory');
    expect(MessageMasker::message('SplFileObject::__construct(/srv/files/john smith.pdf): Failed to open stream: No such file or directory')->value)
        ->toBe('SplFileObject::__construct(?): Failed to open stream: No such file or directory');
    expect(MessageMasker::message('SplFileInfo::openFile(/srv/files/john smith (1).pdf): Failed to open stream: No such file or directory')->value)
        ->toBe('SplFileInfo::openFile(?): Failed to open stream: No such file or directory');
    expect(MessageMasker::message('unlink(/srv/files/john smith (1).pdf): No such file or directory')->value)->toBe('unlink(?): No such file or directory');
    foreach (['storage/logs/a.log', 'storage/framework/views/a.php', 'bootstrap/cache/a.php'] as $file) {
        $message = "file_put_contents(/srv/app/$file): Failed to open stream: Permission denied";
        expect(MessageMasker::message($message, '/srv/app')->value)->toBe(str_replace('/srv/app/', '', $message));
    }
    expect(MessageMasker::message('fopen(/srv/app/storage/framework/sessions/Ab3): x', '/srv/app')->value)->toBe('fopen(?): x');
    expect(MessageMasker::message('require(app/helpers.php): Failed to open stream: No such file or directory')->value)
        ->toBe('require(app/helpers.php): Failed to open stream: No such file or directory');
});
