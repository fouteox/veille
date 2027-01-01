<?php

declare(strict_types=1);

use Composer\Autoload\ClassLoader;
use Symfony\Bundle\FrameworkBundle\FrameworkBundle;
use Symfony\Component\Config\Loader\LoaderInterface;
use Symfony\Component\DependencyInjection\ContainerBuilder;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Kernel;
use Veille\VeilleBundle;

require __DIR__.'/../../../vendor/autoload.php';

// As if these packages were not installed. The router is, but this application does not use it.
foreach (ClassLoader::getRegisteredLoaders() as $loader) {
    $loader->unregister();
    spl_autoload_register(static function (string $class) use ($loader): void {
        if (preg_match('~^(Doctrine|Monolog|Symfony\\\\Component\\\\(Clock|Console|HttpClient|Messenger|Scheduler))\\\\~', $class) !== 1) {
            $loader->loadClass($class);
        }
    });
}

$kernel = new class('prod', false) extends Kernel
{
    #[Override]
    public function registerBundles(): iterable
    {
        return [new FrameworkBundle, new VeilleBundle];
    }

    #[Override]
    public function getProjectDir(): string
    {
        return (string) getenv('TEST_DIRECTORY');
    }

    #[Override]
    public function registerContainerConfiguration(LoaderInterface $loader): void
    {
        $loader->load(static fn (ContainerBuilder $container) => $container->loadFromExtension('framework', ['router' => false]));
    }
};
if (getenv('TEST_ACTION') === 'clear') {
    // The container that "cache:clear" leaves is built in this folder.
    $kernel->boot();
    $kernel->reboot(dirname($kernel->getCacheDir()).'/pro_');
}
$request = Request::create('/');
$request->attributes->set('_controller', static fn (): Response => match (getenv('TEST_ACTION')) {
    'fail' => throw new LogicException,
    'exit' => exit,
    default => new Response,
});
$kernel->terminate($request, $kernel->handle($request));
