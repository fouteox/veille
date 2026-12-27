<?php

declare(strict_types=1);

namespace Veille;

use Composer\InstalledVersions;
use Override;
use Symfony\Component\Console\Command\Command;
use Symfony\Component\DependencyInjection\ContainerBuilder;
use Symfony\Component\DependencyInjection\ContainerInterface;
use Symfony\Component\DependencyInjection\Loader\Configurator\ContainerConfigurator;
use Symfony\Component\DependencyInjection\Loader\Configurator\ServicesConfigurator;
use Symfony\Component\HttpKernel\Bundle\AbstractBundle;
use Veille\Installation\Binary;
use Veille\Installation\Installation;
use Veille\Symfony\Console\BinaryCommand;
use Veille\Symfony\Console\CheckCommand;
use Veille\Symfony\Console\RestartCommand;
use Veille\Symfony\Doctrine\QueryMiddleware;
use Veille\Symfony\Download;
use Veille\Symfony\Environment;
use Veille\Symfony\HttpClient\RecordedHttpClient;
use Veille\Symfony\LogPass;
use Veille\Symfony\Recorders\CommandRecorder;
use Veille\Symfony\Recorders\CurrentUser;
use Veille\Symfony\Recorders\JobRecorder;
use Veille\Symfony\Recorders\LogRecorder;
use Veille\Symfony\Recorders\RequestRecorder;
use Veille\Symfony\Recorders\SafeTracker;
use Veille\Symfony\Recorders\ScheduleRecorder;
use Veille\Symfony\RoutePaths;

use function Symfony\Component\DependencyInjection\Loader\Configurator\closure;
use function Symfony\Component\DependencyInjection\Loader\Configurator\param;
use function Symfony\Component\DependencyInjection\Loader\Configurator\service;
use function Symfony\Component\DependencyInjection\Loader\Configurator\tagged_iterator;

/** Found by Symfony Flex under this name. It has no configuration file: its settings are environment variables, as with Laravel. */
final class VeilleBundle extends AbstractBundle
{
    /** What is given to the binary as it is. */
    private const array BINARY = [
        'VEILLE_PASSWORD', 'VEILLE_LISTEN', 'VEILLE_RELAY_LISTEN', 'VEILLE_RETENTION_DAYS', 'VEILLE_PUBLIC_URL',
        'VEILLE_ALERT_WEBHOOK', 'VEILLE_ALERT_EMAIL', 'VEILLE_ALERT_FROM', 'VEILLE_ALERT_SMTP', 'VEILLE_HEARTBEAT_URL',
        'VEILLE_REPOSITORY', 'VEILLE_SERVER', 'VEILLE_KEY', 'VEILLE_CA', 'VEILLE_CA_KEY', 'VEILLE_ASSISTANT_KEY',
    ];

    #[Override]
    public function build(ContainerBuilder $container): void
    {
        $container->addCompilerPass(new LogPass, priority: LogPass::PRIORITY);
    }

    /** @param array<array-key, mixed> $config */
    #[Override]
    public function loadExtension(array $config, ContainerConfigurator $container, ContainerBuilder $builder): void
    {
        $services = $container->services();
        $services->set(Installation::class)
            ->factory([Environment::class, 'installation'])
            ->args([self::storage($builder).'/veille', $builder->getParameter('kernel.environment') === 'test' ? 'test' : null]);
        self::record($services);
        // An application can answer requests without the console.
        if (class_exists(Command::class)) {
            self::commands($services);
        }
    }

    private static function record(ServicesConfigurator $services): void
    {
        $services->set(CurrentUser::class)->args([service('parameter_bag'), service('security.untracked_token_storage')->nullOnInvalid()]);
        $services->set(SafeTracker::class)->args([
            service(Installation::class),
            service(CurrentUser::class),
            param('kernel.project_dir'),
            // Known when the container is built, which each deployment does.
            substr(InstalledVersions::getRootPackage()['reference'] ?? '', 0, 12),
        ]);
        $services->set(RoutePaths::class)
            ->args([service('router')->nullOnInvalid(), service('config_cache_factory'), param('kernel.build_dir')])
            ->tag('kernel.cache_warmer');
        $services->set(RequestRecorder::class)
            ->args([service(SafeTracker::class), service('request_stack'), service(RoutePaths::class)])
            ->tag('kernel.event_subscriber');
        // The application may have neither messages nor scheduled tasks: nothing calls these two.
        $services->set(JobRecorder::class)->args([service(SafeTracker::class)])->tag('kernel.event_subscriber');
        $services->set(ScheduleRecorder::class)
            ->args([service(SafeTracker::class), tagged_iterator('scheduler.schedule_provider', 'name'), service('clock')->nullOnInvalid()])
            ->tag('kernel.event_subscriber');
        $services->set(RecordedHttpClient::class, RecordedHttpClient::class)
            ->decorate('http_client.transport', invalidBehavior: ContainerInterface::IGNORE_ON_INVALID_REFERENCE)
            ->args([service('.inner'), service(SafeTracker::class)]);
        // Nothing uses these two in an application without Doctrine or Monolog, whose container then leaves them out. Their
        // class is given as well: Symfony would look for it to deduce it from the name.
        $services->set(QueryMiddleware::class, QueryMiddleware::class)->args([service(SafeTracker::class)])->tag('doctrine.middleware');
        $services->set(LogRecorder::class, LogRecorder::class)->args([service(SafeTracker::class)]);
    }

    private static function commands(ServicesConfigurator $services): void
    {
        $services->set(CommandRecorder::class)->args([service(SafeTracker::class)])->tag('kernel.event_subscriber');
        $services->set(Binary::class)->args([
            service(Installation::class),
            '%env(default::VEILLE_BINARY)%',
            closure([Download::class, 'get']),
        ]);
        $settings = array_combine(self::BINARY, array_map(static fn (string $name): string => "%env(default::$name)%", self::BINARY));
        foreach (BinaryCommand::DESCRIPTIONS as $subcommand => $description) {
            $name = $subcommand === '' ? 'veille' : "veille:$subcommand";
            $services->set("veille.command.$name", BinaryCommand::class)
                ->args([service(Binary::class), $settings, $subcommand])
                ->tag('console.command', ['command' => $name, 'description' => $description]);
        }
        $services->set(CheckCommand::class)
            ->args([service(Installation::class), '%env(default::VEILLE_SERVER)%'])
            ->tag('console.command');
        $services->set(RestartCommand::class)->args([service(Binary::class)])->tag('console.command');
    }

    /** A folder that the next deployment and "cache:clear" keep. */
    private static function storage(ContainerBuilder $container): string
    {
        $shared = $container->hasParameter('kernel.share_dir') ? $container->getParameter('kernel.share_dir') : null;

        return is_string($shared) && $shared !== $container->getParameter('kernel.cache_dir') ? $shared : '%kernel.project_dir%/var';
    }
}
