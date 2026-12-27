<?php

declare(strict_types=1);

namespace Veille\Symfony;

use Override;
use Symfony\Component\Config\ConfigCacheFactoryInterface;
use Symfony\Component\Config\ConfigCacheInterface;
use Symfony\Component\HttpKernel\CacheWarmer\CacheWarmerInterface;
use Symfony\Component\Routing\Route;
use Symfony\Component\Routing\RouterInterface;

/** The path of each route, by name. A request knows only the name, and its router reads all of its files to give the path. */
final class RoutePaths implements CacheWarmerInterface
{
    private const string FILE = '/veille_route_paths.php';

    /** @var ?array<array-key, mixed> */
    private ?array $paths = null;

    /** @param string $directory where the router keeps its own files */
    public function __construct(
        private readonly ?RouterInterface $router,
        private readonly ConfigCacheFactoryInterface $cache,
        private readonly string $directory,
    ) {}

    /** @param mixed $locale the "_locale" of the request: a route with one path for each language has as many names here */
    public function of(string $route, mixed $locale): ?string
    {
        $this->paths ??= $this->read($this->directory);
        $path = (is_string($locale) ? $this->paths["$route.$locale"] ?? null : null) ?? $this->paths[$route] ?? null;

        return is_string($path) ? $path : null;
    }

    /** @return list<string> */
    #[Override]
    public function warmUp(string $cacheDir, ?string $buildDir = null): array
    {
        // As the router does: the other folder may be only what is written while the application runs.
        if ($buildDir !== null) {
            $this->read($buildDir);
        }

        return [];
    }

    #[Override]
    public function isOptional(): bool
    {
        return true;
    }

    /** @return array<array-key, mixed> */
    private function read(string $directory): array
    {
        $router = $this->router;
        if ($router === null) {
            return [];
        }
        // Written again when a route changes, if the application watches its files, as in development.
        $file = $this->cache->cache($directory.self::FILE, static function (ConfigCacheInterface $cache) use ($router): void {
            $routes = $router->getRouteCollection();
            $paths = array_map(static fn (Route $route): string => $route->getPath(), $routes->all());
            $cache->write('<?php return '.var_export($paths, true).';', $routes->getResources());
        })->getPath();

        return (array) require $file;
    }
}
