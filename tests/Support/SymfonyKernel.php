<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use Doctrine\Bundle\DoctrineBundle\DoctrineBundle;
use Monolog\Handler\TestHandler;
use Monolog\Level;
use OutOfBoundsException;
use Override;
use Symfony\Bundle\FrameworkBundle\FrameworkBundle;
use Symfony\Bundle\FrameworkBundle\Kernel\MicroKernelTrait;
use Symfony\Bundle\MonologBundle\MonologBundle;
use Symfony\Bundle\SecurityBundle\SecurityBundle;
use Symfony\Bundle\TwigBundle\TwigBundle;
use Symfony\Component\Clock\MockClock;
use Symfony\Component\DependencyInjection\Loader\Configurator\ContainerConfigurator;
use Symfony\Component\HttpKernel\Kernel;
use Symfony\Component\Routing\Loader\Configurator\RoutingConfigurator;
use Symfony\Component\Security\Core\User\InMemoryUser;
use Veille\VeilleBundle;

use function Symfony\Component\DependencyInjection\Loader\Configurator\service;

/** A Symfony application, whose folder holds only its templates and what Symfony writes. */
final class SymfonyKernel extends Kernel
{
    use MicroKernelTrait;

    /** Its container is compiled once: every setting of Veille is read when it runs. */
    public function __construct(private readonly string $directory, string $environment = 'prod')
    {
        parent::__construct($environment, debug: false);
    }

    #[Override]
    public function registerBundles(): iterable
    {
        // Veille must not need to come after those that it completes.
        return [new VeilleBundle, new FrameworkBundle, new SecurityBundle, new TwigBundle, new MonologBundle, new DoctrineBundle];
    }

    #[Override]
    public function getProjectDir(): string
    {
        return $this->directory;
    }

    #[Override]
    public function getShareDir(): string
    {
        return "$this->directory/var/share";
    }

    private function configureContainer(ContainerConfigurator $container): void
    {
        $container->extension('framework', [
            'secret' => '%env(APP_SECRET)%',
            'router' => ['utf8' => true],
            'session' => ['storage_factory_id' => 'session.storage.factory.mock_file'],
            'exceptions' => [
                Unavailable::class => ['status_code' => 503],
                OutOfBoundsException::class => ['status_code' => 404, 'log_level' => 'error', 'log_channel' => 'payment'],
            ],
            'messenger' => [
                'failure_transport' => 'failed',
                'transports' => ['failed' => 'queue://', 'async' => [
                    'dsn' => 'queue://',
                    'retry_strategy' => ['max_retries' => 1, 'delay' => 0],
                ]],
            ],
            'http_client' => [
                'mock_response_factory' => RemoteService::class,
                'scoped_clients' => ['retried' => ['base_uri' => 'https://retried.example.com', 'retry_failed' => ['delay' => 0]]],
            ],
        ]);
        $container->extension('monolog', [
            'channels' => ['deprecation', 'payment'],
            'handlers' => ['main' => ['type' => 'service', 'id' => TestHandler::class]],
        ]);
        $container->extension('doctrine', ['dbal' => ['driver' => 'pdo_sqlite', 'memory' => true]]);
        $container->extension('security', [
            'password_hashers' => [InMemoryUser::class => 'plaintext'],
            'providers' => ['memory' => ['memory' => ['users' => ['ada' => ['password' => 'secret'], 'alan' => ['password' => 'secret']]]]],
            'firewalls' => ['main' => ['lazy' => true, 'http_basic' => true]],
            'access_control' => [['path' => '^/account', 'roles' => 'IS_AUTHENTICATED']],
        ]);
        $container->services()
            // It keeps the lines for itself: no handler after it receives them.
            ->set(TestHandler::class)->public()->args([Level::Debug, false])
            ->set(RemoteService::class)->public()
            ->set('clock', MockClock::class)->public()->args(['2027-03-10 02:59:30'])
            ->alias('test.tracker', 'veille.tracker')->public()
            ->alias('test.retried', 'retried')->public()
            ->set(SymfonyApplication::class)->public()->autowire()->autoconfigure()->tag('controller.service_arguments')
            ->set(SymfonySchedule::class)->public()->autoconfigure()
            ->set(QueueFactory::class)->autoconfigure()->args([service('clock')])
            ->set(Printer::class)->autowire()->autoconfigure();
    }

    private function configureRoutes(RoutingConfigurator $routes): void
    {
        $routes->import(SymfonyApplication::class, 'attribute');
    }
}
