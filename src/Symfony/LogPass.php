<?php

declare(strict_types=1);

namespace Veille\Symfony;

use Override;
use Symfony\Component\DependencyInjection\ChildDefinition;
use Symfony\Component\DependencyInjection\Compiler\CompilerPassInterface;
use Symfony\Component\DependencyInjection\ContainerBuilder;
use Symfony\Component\DependencyInjection\Reference;

/** Gives every line of every channel of Monolog to Veille, whatever the handlers of the application keep. */
final class LogPass implements CompilerPassInterface
{
    /** After Monolog, which creates its channels at 0. */
    public const int PRIORITY = -16;

    /** What every channel of Monolog extends. */
    private const string CHANNEL = 'monolog.logger_prototype';

    #[Override]
    public function process(ContainerBuilder $container): void
    {
        foreach ($container->getDefinitions() as $definition) {
            // Their tag only exists since MonologBundle 3.11.
            if ($definition instanceof ChildDefinition && $definition->getParent() === self::CHANNEL) {
                // The last one added comes first: a handler of the application may stop the line.
                $definition->addMethodCall('pushHandler', [new Reference('veille.recorder.log')]);
            }
        }
    }
}
