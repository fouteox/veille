<?php

declare(strict_types=1);

namespace Veille\Symfony;

use Override;
use Symfony\Component\DependencyInjection\Compiler\CompilerPassInterface;
use Symfony\Component\DependencyInjection\ContainerBuilder;
use Symfony\Component\DependencyInjection\Reference;
use Veille\Symfony\Recorders\LogRecorder;

/** Gives every line of every channel of Monolog to Veille, whatever the handlers of the application keep. */
final class LogPass implements CompilerPassInterface
{
    /** After Monolog, which creates its channels at 0. */
    public const int PRIORITY = -16;

    #[Override]
    public function process(ContainerBuilder $container): void
    {
        foreach (array_keys($container->findTaggedServiceIds('monolog.channel_logger')) as $logger) {
            // The last one added comes first: a handler of the application may stop the line.
            $container->getDefinition($logger)->addMethodCall('pushHandler', [new Reference(LogRecorder::class)]);
        }
    }
}
