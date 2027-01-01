<?php

declare(strict_types=1);

use Composer\InstalledVersions;
use Symfony\Component\Config\ConfigCacheFactory;
use Symfony\Component\Config\Resource\FileResource;
use Symfony\Component\Config\Resource\SelfCheckingResourceChecker;
use Symfony\Component\Config\ResourceCheckerConfigCacheFactory;
use Symfony\Component\DependencyInjection\ContainerBuilder;
use Symfony\Component\DependencyInjection\ParameterBag\ParameterBag;
use Symfony\Component\Process\Process;
use Symfony\Component\Routing\Loader\ClosureLoader;
use Symfony\Component\Routing\Route;
use Symfony\Component\Routing\RouteCollection;
use Symfony\Component\Routing\Router;
use Veille\Entries\RouteLabel;
use Veille\Symfony\Environment;
use Veille\Symfony\RoutePaths;
use Veille\Tests\Support\Listener;
use Veille\VeilleBundle;

it('reads the settings that a Laravel application reads', function () {
    $names = static function (string ...$files): array {
        $code = implode(array_map(static fn (string $file): string => (string) file_get_contents(dirname(__DIR__, 2).$file), $files));
        preg_match_all('~\b(VEILLE_[A-Z_]+)\b~', $code, $found);
        $names = array_unique($found[1]);
        sort($names);

        return $names;
    };

    expect($names('/src/VeilleBundle.php', '/src/Symfony/Environment.php', '/src/Symfony/Recorders/SafeTracker.php'))->toBe($names('/config/veille.php'));
});

it('sends the names of the application, of the server and of the release', function () {
    $this->start(['VEILLE_APP_NAME' => 'Shop', 'VEILLE_SERVER_NAME' => 'web-1', 'VEILLE_RELEASE' => 'v7']);

    $this->visit('/orders/42');

    expect($this->frames()->entries()->rows('application', 'server', 'release'))->toBe([['Shop', 'web-1', 'v7']]);
});

it('keeps the part of the queries that the setting asks for', function (string $percent, int $kept) {
    $this->start(['VEILLE_SAMPLE_PERCENT' => $percent]);

    $this->visit('/orders/42');

    expect($this->frames()->entries()->rows('sample_percent'))->toBe([[$kept]]);
})->with([['0', 0], ['', 100], ['20', 20]]);

it('writes the path of the routes when the application is deployed', function () {
    $file = $this->kernel->getCacheDir().'/veille_route_paths.php';
    @unlink($file);

    $this->command('cache:warmup');

    expect(require $file)->toMatchArray(['order' => '/orders/{id}', 'localized_order.fr' => '/fr/commandes/{id}']);
});

it('prepares an application that has no router', function () {
    expect(new RoutePaths(null, new ConfigCacheFactory(false), $this->directory)->warmUp($this->directory, $this->directory))->toBe([]);
});

it('knows a route as soon as it changes, when the application watches its files', function () {
    $file = "$this->directory/routes.php";
    $read = function (string $path) use ($file): ?string {
        file_put_contents($file, $path);
        $router = new Router(new ClosureLoader, static function () use ($file, $path): RouteCollection {
            $routes = new RouteCollection;
            $routes->add('order', new Route($path));
            $routes->addResource(new FileResource($file));

            return $routes;
        });

        return new RoutePaths($router, new ResourceCheckerConfigCacheFactory([new SelfCheckingResourceChecker]), $this->directory)->of('order', null);
    };

    expect($read('/orders'))->toBe('/orders');
    touch("$this->directory/veille_route_paths.php", time() - 10);
    expect($read('/sales'))->toBe('/sales');
});

it('reads a setting where Symfony looks for it, in the same order', function () {
    putenv('VEILLE_TEST=process');
    expect(Environment::get('VEILLE_TEST'))->toBe('process');
    $_SERVER['VEILLE_TEST'] = 'server';
    expect(Environment::get('VEILLE_TEST'))->toBe('server');
    $_ENV['VEILLE_TEST'] = 'false';
    expect(Environment::get('VEILLE_TEST'))->toBe('false')
        ->and(Environment::isOn('VEILLE_TEST'))->toBeFalse();
})->after(function () {
    putenv('VEILLE_TEST');
    unset($_ENV['VEILLE_TEST'], $_SERVER['VEILLE_TEST']);
});

it('never stops the application when Veille fails', function () {
    // Its folder is a file: nothing can be read nor written there.
    $this->start(['VEILLE_SOCKET' => __FILE__.'/events.sock']);

    expect($this->visit('/orders/42')->getStatusCode())->toBe(200);
    $this->tracker()->record(static fn () => throw new Error('Broken'));
});

it('sends by default the name of the machine and the deployed version', function () {
    $this->visit('/orders/42');

    expect($this->frames()->entries()->rows('server', 'release'))
        ->toBe([[gethostname(), substr((string) InstalledVersions::getRootPackage()['reference'], 0, 12)]]);
});

it('leaves nothing behind when the process starts the application again', function () {
    $this->visit('/orders/42');
    $before = WeakReference::create($this->tracker());

    $this->kernel->shutdown();
    $this->start();
    gc_collect_cycles();

    expect($before->get())->toBeNull();
});

it('keeps its data when "cache:clear" has built the container', function () {
    $container = new ContainerBuilder(new ParameterBag([
        'kernel.environment' => 'prod', 'kernel.project_dir' => '/app', 'kernel.cache_dir' => '/app/var/cache/pro_', 'kernel.share_dir' => '/app/var/cache/prod',
    ]));
    new VeilleBundle()->getContainerExtension()?->load([], $container);
    // It then gives the name of the cache to this folder.
    $container->setParameter('kernel.cache_dir', '/app/var/cache/prod');

    expect($container->get('veille.installation'))->toHaveProperty('directory', '/app/var/veille');
});

it('keeps its data in the application when Symfony shares no folder', function () {
    expect(Environment::installation(null, '/app/var/cache/prod', '/app', null)->directory)->toBe('/app/var/veille');
});

it('works in an application that has only the core of Symfony', function (string $action, array $entry) {
    // Without a shared folder, Symfony gives its cache, which each deployment empties.
    mkdir("$this->directory/var/veille", recursive: true);
    $veille = new Listener("$this->directory/var/veille/events.sock");
    touch("$this->directory/var/veille/events.sock.pid");

    new Process([PHP_BINARY, __DIR__.'/../Fixtures/symfony/minimal.php'], env: [
        'VEILLE_SOCKET' => false,
        'TEST_DIRECTORY' => $this->directory,
        'TEST_ACTION' => $action,
    ])->mustRun();

    expect($veille->frames()->entries()->rows('label', 'status', 'exception_class'))->toBe([$entry]);
})->with([
    ['answer', [RouteLabel::UNMATCHED, 200, '']],
    ['fail', [RouteLabel::UNMATCHED, 500, 'LogicException']],
    ['exit', [RouteLabel::UNMATCHED, 200, '']],
]);
