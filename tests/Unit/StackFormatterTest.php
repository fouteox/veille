<?php

declare(strict_types=1);

use Illuminate\Filesystem\Filesystem;
use Illuminate\Pipeline\Pipeline;
use Veille\Masking\StackFormatter;
use Veille\Tests\Support\Directory;
use Veille\Tests\Support\Protocol;

/** @param Closure(string): mixed $callback gets a secret, which must not leave with the stack */
function caught(Closure $callback): Throwable
{
    try {
        $callback(CANARY);
    } catch (Throwable $error) {
        return $error;
    }
    throw new LogicException('No exception');
}

function deep(int $depth): Throwable
{
    return $depth > 0 ? deep($depth - 1) : new Exception('bottom');
}

test('five causes are kept at most', function () {
    $error = new RuntimeException('level 1');
    foreach (range(2, 8) as $level) {
        $error = new RuntimeException("level $level", 0, $error);
    }
    expect(substr_count(new StackFormatter('')->exception($error)->value, 'caused by: '))->toBe(5);
});

test('the place of a cause thrown by the application is enough', function () {
    $stack = new StackFormatter(dirname(__DIR__))->exception(new Exception('', 0, deep(1)));
    expect(substr_count($stack->value, 'caused by: '))->toBe(1);
});

// Laravel always wraps PDO errors in the same place: the cause teaches nothing.
test('the PDO cause of a PDO error is left out', function () {
    $error = new PDOException('wrapped', 0, new PDOException('refused', 0, new RuntimeException('origin')));
    expect(new StackFormatter('')->exception($error)->value)
        ->not->toContain('caused by: PDOException')
        ->toContain('caused by: RuntimeException');
});

// The source code of a cached closure is its file name.
test('a file shows neither code nor an absolute path', function (string $file, string $expected) {
    expect(new StackFormatter('/srv/app')->exception(errorAt($file, 12))->value)->toBe($expected);
    expect(new StackFormatter('/srv/app/')->exception(errorAt($file, 12))->value)->toBe($expected);
})->with([
    ["laravel-serializable-closure://function () { \$a = 'Zq9canary'; }", '[closure]:12'],
    ['phar:///srv/app/tool.phar/src/a.php', '[external]/a.php:12'],
    ['/srv/app/routes/web.php', 'routes/web.php:12'],
    ['/srv/application/a.php', '[external]/a.php:12'],
]);

test('a stack has neither arguments nor absolute paths', function () {
    $error = caught(static function (string ...$arguments): void {
        array_map(static fn () => throw new LogicException, $arguments);
    });
    $stack = new StackFormatter(dirname(__DIR__))->exception($error);
    expect($stack->truncated)->toBeFalse();
    $lines = explode("\n", $stack->value);
    expect($lines[0])->toMatch('~^Unit/StackFormatterTest\.php:\d+$~');
    expect($lines[1])->toMatch('~^\[internal\] \S*\{closure\}$~');
    expect($lines[2])->toMatch('~^Unit/StackFormatterTest\.php:\d+ array_map$~');
    expect($stack->value)->not->toContain(CANARY)->not->toContain(__DIR__);
    expect(new StackFormatter('/elsewhere')->exception($error)->value)->toStartWith('[external]/StackFormatterTest.php:');
});

test('the words of a stack are those of the protocol', function () {
    $words = Protocol::read()->stack;
    $call = static fn (string $file): array => ['file' => "/srv/$file", 'line' => 1, 'function' => str_repeat('f', 1000)];
    $cut = static fn (int $calls): string => new StackFormatter('/srv')->calls([...array_fill(0, 9, $call('app/a.php')), ...array_fill(0, $calls, $call('vendor/a.php'))])->value;
    expect($cut(1))->toEndWith("\n".$words['one_omitted']);
    expect($cut(2))->toEndWith("\n".$words['omitted']);
    $error = new Exception('', 0, errorAt('/elsewhere/a.php', 1));
    expect(new StackFormatter('/srv')->exception($error)->value)->toContain("\n".$words['cause'].'LogicException '.$words['external'].'a.php:1');
    expect(new StackFormatter('/srv')->calls([['function' => 'array_map']])->value)->toStartWith($words['internal']);
});

test('a deep stack is cut between two lines', function () {
    $stack = new StackFormatter(dirname(__DIR__))->exception(deep(1000));
    expect($stack->truncated)->toBeTrue();
    expect(strlen($stack->value))->toBeLessThanOrEqual(8192);
    expect($stack->value)->toEndWith(' deep');
});

// The cause keeps its location, and the call made by the application.
test('an exception thrown again keeps the line of the application', function (int $depth) {
    $root = dirname(__DIR__).'/Fixtures/application';
    require_once "$root/vendor/engine/view.php";
    require_once "$root/page.php";
    $error = caught(static fn (string $secret): mixed => engine(
        $depth,
        static fn () => wrap(static fn (): mixed => engine($depth, static fn () => page($secret))),
    ));
    $stack = new StackFormatter($root)->exception($error);
    expect(array_slice(explode("\n", $stack->value), 0, 3))->toBe([
        'vendor/engine/view.php:15',
        'caused by: DomainException vendor/engine/view.php:20',
        'caused by: page.php:7 refuse',
    ]);
    expect($stack->truncated)->toBeFalse();
    expect(strlen($stack->value))->toBeLessThanOrEqual(8192);
    expect($stack->value)->not->toContain(CANARY);
    expect(preg_match('~^\[\d+ frames omitted\]$~m', $stack->value))->toBe($depth === 1000 ? 1 : 0);
})->with([2, 1000]);

test('omitted frames are counted between two lines of the application', function () {
    $call = static fn (string $file): array => ['file' => "/srv/$file", 'line' => 7, 'function' => 'f'];
    $stack = new StackFormatter('/srv')->calls([
        $call('app/A.php'),
        ...array_fill(0, 500, $call('vendor/a.php')),
        $call('app/B.php'),
        ...array_fill(0, 300, $call('vendor/b.php')),
        $call('app/C.php'),
    ]);
    expect($stack->truncated)->toBeFalse();
    // Nothing more is omitted than what does not fit.
    expect(strlen($stack->value))->toBeBetween(8192 - 100, 8192);
    $kept = substr_count($stack->value, 'vendor/a.php');
    $outline = array_values(array_filter(
        explode("\n", $stack->value),
        static fn (string $line): bool => ! str_contains($line, 'vendor/a.php'),
    ));
    expect($outline)->toBe(['app/A.php:7', '['.(500 - $kept).' frames omitted]', 'app/B.php:7 f', '[300 frames omitted]', 'app/C.php:7 f']);
});

test('a stack that is too long keeps the place of the error', function () {
    $call = static fn (string $file): array => ['file' => "/srv/$file", 'line' => 7, 'function' => 'f'];
    $stack = new StackFormatter('/srv')->calls([$call('vendor/a.php'), ...array_fill(0, 1000, $call('app/A.php'))]);
    expect($stack->value)->toStartWith("vendor/a.php:7\napp/A.php:7 f\n");
});

test('a single omitted frame is announced in the singular', function () {
    $frame = static fn (string $function): array => ['file' => '/srv/vendor/a.php', 'line' => 1, 'function' => $function];
    $own = ['file' => '/srv/app/a.php', 'line' => 1, 'function' => str_repeat('a', 1000)];
    $stack = new StackFormatter('/srv')->calls([...array_fill(0, 8, $own), $frame(str_repeat('b', 900)), $own]);
    expect($stack->value)->toContain("\n[1 frame omitted]\n");
});

test('the call site is the nearest line of the application', function () {
    $call = static fn (string $file, string $class, string $function): array => ['file' => $file, 'line' => 7, 'class' => $class, 'function' => $function];
    $eloquent = $call('/srv/vendor/laravel/framework/Model.php', 'Builder', 'get');
    $middleware = '/srv/app/Http/Middleware/Locale.php';
    $next = $call($middleware, Pipeline::class, '{closure:Illuminate\Pipeline\Pipeline::carry():1}');
    $index = $call('/srv/public/index.php', 'App', 'handleRequest');
    expect(callSite($eloquent, $call('/srv/app/Http/Orders.php', 'App\Models\Order', 'find'), $next, $index))->toBe('app/Http/Orders.php:7');
    expect(callSite($eloquent, $index))->toBeNull();
    // A middleware is a call site only if it queries the database itself.
    expect(callSite($eloquent, $next, $index))->toBe('');
    expect(callSite($eloquent, $call($middleware, 'Order', 'find'), $next))->toBe('app/Http/Middleware/Locale.php:7');
    // A pipeline started by the application does come from it.
    expect(callSite($eloquent, $call('/srv/app/Import.php', Pipeline::class, 'then')))->toBe('app/Import.php:7');
    expect(callSite($eloquent, $call('/srv/artisan', 'App', 'handleCommand')))->toBeNull();
    expect(callSite($eloquent, $call('/srv/bin/console', 'App', 'run')))->toBeNull();
    expect(callSite($call('/home/dana/lib/Db.php', 'Db', 'get')))->toBeNull();
});

test('a compiled view has the name of its template', function (string $file, string $expected) {
    $root = dirname(__DIR__).'/Fixtures/application';
    $stack = new StackFormatter($root);
    expect($stack->template("$file:3"))->toBe($expected);
    expect($stack->calls([['file' => "$root/$file", 'line' => 3, 'function' => 'f']])->value)->toBe($expected);
    expect($stack->exception(errorAt('/srv/a.php', 1, '', errorAt("$root/$file", 3)))->value)
        ->toBe("[external]/a.php:1\ncaused by: LogicException $expected");
})->with([
    ['storage/framework/views/named.php', '[external]/orders.blade.php'],
    ['storage/framework/views/unnamed.php', 'storage/framework/views/unnamed.php:3'],
    ['storage/framework/views/deleted.php', 'storage/framework/views/deleted.php:3'],
    ['app/A.php', 'app/A.php:3'],
]);

test('a template compiled by Twig has its name and its line', function (string $file, int $line, string $expected) {
    $root = dirname(__DIR__).'/Fixtures/application';
    $call = ['file' => "$root/$file", 'line' => $line, 'function' => 'f'];
    $stack = new StackFormatter($root);
    expect($stack->calls([$call])->value)->toBe($expected);
    // The place of a repeated query, read again at the end of the entry.
    expect($stack->template((string) $stack->callSite([$call])))->toBe($expected);
})->with([
    'before any line' => ['var/cache/prod/twig/ab/orders.php', 5, 'templates/shop/orders.html.twig'],
    'on a line' => ['var/cache/prod/twig/ab/orders.php', 7, 'templates/shop/orders.html.twig:12'],
    'on the next one' => ['var/cache/prod/twig/ab/orders.php', 9, 'templates/shop/orders.html.twig:14'],
    'of a bundle' => ['var/cache/prod/twig/ab/bundle.php', 7, '@Shop/orders.html.twig:12'],
    'removed since' => ['var/cache/prod/twig/ab/deleted.php', 9, 'var/cache/prod/twig/ab/deleted.php:9'],
]);

test('what Symfony writes in its cache is not the code of the application', function () {
    $container = ['file' => '/srv/var/cache/prod/ContainerAbc/getShopService.php', 'line' => 9, 'class' => 'ContainerAbc', 'function' => 'do'];
    expect(callSite($container))->toBeNull();
    expect(new StackFormatter('/srv')->calls([$container])->value)->toBe('[external]/getShopService.php:9');
});

// Deployer, Envoyer and Forge share "storage" between the releases. PHP gives the real path of the files.
test('a compiled view has the name of its template in a storage folder shared between releases', function () {
    $folder = Directory::temporary();
    mkdir("$folder/storage/framework/views", recursive: true);
    mkdir("$folder/release");
    symlink("$folder/storage", "$folder/release/storage");
    file_put_contents("$folder/storage/framework/views/a.php", "<?php /**PATH $folder/release/resources/views/orders.blade.php ENDPATH**/ ?>");
    $error = errorAt((string) realpath("$folder/release/storage/framework/views/a.php"), 3);
    $stack = new StackFormatter("$folder/release");
    expect($stack->exception($error)->value)->toBe('resources/views/orders.blade.php');
    expect($stack->callSite([['file' => $error->getFile(), 'line' => 3, 'function' => 'f']]))->toBe('storage/framework/views/a.php:3');
    new Filesystem()->deleteDirectory($folder);
});

test('a stack keeps one call per line, in UTF-8', function () {
    $error = errorAt("/srv/app/a\nb\xff.php", 1);
    expect(new StackFormatter('/srv')->exception($error)->value)->toBe('app/a b?.php:1');
    $long = ['file' => '/srv/a.php', 'line' => 1, 'function' => str_repeat('é', 1000)];
    [, $call] = explode("\n", new StackFormatter('/srv')->calls([$long, $long])->value);
    expect($call)->toBe('a.php:1 '.str_repeat('é', 508));
});

/** @param array{file: string, line: int, class: string, function: string} ...$calls that led to a query, the nearest first */
function callSite(array ...$calls): ?string
{
    return new StackFormatter('/srv')->callSite([['function' => 'query'], ...array_values($calls)]);
}
