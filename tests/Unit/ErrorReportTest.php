<?php

declare(strict_types=1);

use GuzzleHttp\Exception\RequestException;
use GuzzleHttp\Psr7\Request;
use GuzzleHttp\Psr7\Response;
use Illuminate\Http\Client\RequestException as HttpException;
use Illuminate\Http\Client\Response as HttpResponse;
use Illuminate\Support\Facades\Facade;
use Veille\Masking\ErrorReport;
use Veille\Tests\Support\Protocol;

test('messages can be masked as a whole', function () {
    $report = ErrorReport::fromException(new RuntimeException('Division by zero'), maskMessage: true);
    expect($report->message)->toBe(Protocol::read()->labels['masked_message']);
    expect($report->truncated)->toBeFalse();
});

// Laravel copies the values around any error that happens during a query, not only those of PDO.
test('the values copied by Laravel are removed', function (string $message, Throwable $origin) {
    $wrapped = new PDOException("$message (Connection: sqlite, SQL: insert into t values (".CANARY.'))', 0, $origin);
    expect(ErrorReport::fromException($wrapped)->message)->toBe($message);
})->with([
    ['SQLSTATE[23000]: Duplicate entry', fn () => new PDOException('SQLSTATE[23000]: Duplicate entry')],
    ['Array to string conversion', fn () => new ErrorException('Array to string conversion')],
]);

// Messages of MySQL, SQL Server and PostgreSQL: none of them escapes the quotes of the value.
test('a value that holds a quote is masked up to its end, and the rest stays', function (string $message, string $masked) {
    $error = new PDOException($message." (Connection: mysql, Host: 127.0.0.1, SQL: insert into t values ('".CANARY."'))");
    expect(ErrorReport::fromException($error)->message)->toBe($masked);
})->with([
    ["SQLSTATE[23000]: 1062 Duplicate entry 'James' ".CANARY."' for key 'users.name'", 'SQLSTATE[23000]: 1062 Duplicate entry ?'],
    ["SQLSTATE[23000]: 1062 Duplicate entry 'James' ".CANARY.' ('.CANARY.")' for key 'users.name'", 'SQLSTATE[23000]: 1062 Duplicate entry ?'],
    ["SQLSTATE[22018]: converting the nvarchar value 'a '1' ".CANARY."' to data type int.", 'SQLSTATE[22018]: converting the nvarchar value ? to data type int.'],
    ["SQLSTATE[23000]: duplicate key in object 'dbo.users'. The duplicate key value is (James' ".CANARY.').', 'SQLSTATE[23000]: duplicate key in object ?'],
    ['SQLSTATE[22P02]: 7 ERROR:  invalid input syntax for type integer: "a "b" '.CANARY."\"\nCONTEXT:  unnamed portal parameter $1 = '...'", 'SQLSTATE[22P02]: 7 ERROR:  invalid input syntax for type integer: ?'],
    ['SQLSTATE[22P02]: 7 ERROR:  invalid input syntax for type integer: "a "b" '.CANARY."\n\"", 'SQLSTATE[22P02]: 7 ERROR:  invalid input syntax for type integer: ?'],
    ['SQLSTATE[22P02]: 7 ERROR:  invalid input syntax for type integer: "a "b" '.CANARY.str_repeat(' ', 8192).'"', 'SQLSTATE[22P02]: 7 ERROR:  invalid input syntax for type integer: ?'],
    ["SQLSTATE[23000]: 1062 Duplicate entry 'a 'b' ".CANARY."\n' for key 'users.name'", 'SQLSTATE[23000]: 1062 Duplicate entry ?'],
    ['SQLSTATE[22P02]: 7 FEHLER:  ungültige Eingabesyntax für Typ integer: »'.CANARY.'«', 'SQLSTATE[22P02]: 7 FEHLER:  ungültige Eingabesyntax für Typ integer: ?'],
    ['SQLSTATE[23503]: 7 ERROR:  insert or update on table "orders" violates foreign key constraint "orders_user"', 'SQLSTATE[23503]: 7 ERROR:  insert or update on table ? violates foreign key constraint ?'],
    ["Import of 'a.csv' failed: SQLSTATE[23000]: 1048 Column 'email' cannot be null", "Import of ? failed: SQLSTATE[23000]: 1048 Column 'email' cannot be null"],
    ['SQLSTATE[08006] [7] connection to server at "10.0.0.1", port 5432 failed: FATAL:  database "shop" does not exist', 'SQLSTATE[08006] [7] connection to server at ?, port 5432 failed: FATAL:  database ? does not exist'],
    ["SQLSTATE[42P01]: 7 ERREUR:  la relation « missing » n'existe pas\nLINE 1: select '".CANARY."'", "SQLSTATE[42P01]: 7 ERREUR:  la relation ? n'existe pas"],
]);

// Guzzle writes the answer of the other service in its message, and Laravel does the same in its own way.
test('the answer of another service is removed', function () {
    $response = new Response(422, body: '<name>'.CANARY.'</name>');
    $errors = [RequestException::create(new Request('GET', 'https://api.example.com/'.CANARY), $response), new HttpException(new HttpResponse($response))];
    foreach ($errors as $error) {
        expect($error->getMessage())->toContain(CANARY);
        expect(ErrorReport::fromException($error)->message)->not->toContain(CANARY);
    }
});

test('an error report names an anonymous class without its path', function () {
    expect(ErrorReport::fromException(new class('x') extends LogicException {})->class)->toBe('LogicException@anonymous');
});

test('a logged error starts where the application calls the log', function (string $file, string $location) {
    $frame = static fn (string $class, string $function, string $file): array => ['class' => $class, 'type' => '->', 'function' => $function, 'file' => $file, 'line' => 7];
    $frames = [
        $frame('Veille\Entries\Entry', 'log', '/srv/vendor/fouteox/veille/src/Recorders/EntryTracker.php'),
        $frame('Illuminate\Events\Dispatcher', 'dispatch', '/srv/vendor/laravel/framework/Logger.php'),
        $frame('Illuminate\Log\Logger', 'error', '/srv/vendor/laravel/framework/LogManager.php'),
        $frame('Illuminate\Log\LogManager', 'error', '/srv/vendor/laravel/framework/Facade.php'),
        $frame(Facade::class, '__callStatic', $file),
        $frame('App\Pay', 'refund', '/srv/app/Http/Orders.php'),
    ];
    $report = ErrorReport::fromLog('error', 'Refused', $frames, '/srv');
    expect($report->class)->toBe(Protocol::read()->labels['logged_error']);
    expect($report->message)->toBe('Refused');
    expect($report->stack)->toBe("$location\napp/Http/Orders.php:7 App\Pay->refund");
    expect($report->truncated)->toBeFalse();
})->with([
    ['/srv/app/Pay.php', 'app/Pay.php:7'],
    ['/srv/vendor/a/Pay.php', 'vendor/a/Pay.php:7'],
    ['/elsewhere/My Pay.php', '[external]/My Pay.php:7'],
]);

test('a logged error is masked like an exception', function () {
    $error = new DomainException('Refused for "'.CANARY.'"');
    expect(ErrorReport::fromLog('error', (string) $error, [], '/srv')->message)
        ->toStartWith('DomainException: Refused for ?')->not->toContain('Stack trace')->not->toContain('#0');
    $masked = ErrorReport::fromLog('error', 'Refused', [], '/srv', maskMessage: true);
    expect([$masked->message, $masked->stack, $masked->truncated])->toBe(['[masked]', '[internal]', false]);
    expect(ErrorReport::fromLog('error', str_repeat('word ', 3000), [], '/srv')->truncated)->toBeTrue();
});
