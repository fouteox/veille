<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use Closure;
use Doctrine\DBAL\Connection;
use LogicException;
use Monolog\Handler\TestHandler;
use Psr\Log\LoggerInterface;
use Symfony\Component\Console\Attribute\Argument;
use Symfony\Component\Console\Attribute\AsCommand;
use Symfony\Component\Console\Style\SymfonyStyle;
use Symfony\Component\EventDispatcher\Attribute\AsEventListener;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Event\TerminateEvent;
use Symfony\Component\HttpKernel\Exception\AccessDeniedHttpException;
use Symfony\Component\Messenger\Attribute\AsMessageHandler;
use Symfony\Component\Messenger\MessageBusInterface;
use Symfony\Component\Routing\Attribute\Route;
use Symfony\Contracts\HttpClient\HttpClientInterface;
use Twig\Environment;

/** The code of the Symfony application. A test gives what its command, or the end of its request, must do. */
final class SymfonyApplication
{
    /** @var ?Closure(self, ?Invoice=): mixed */
    public ?Closure $work = null;

    /** @var ?Closure(self): mixed */
    public ?Closure $afterResponse = null;

    public function __construct(
        public readonly Connection $database,
        public readonly LoggerInterface $logger,
        public readonly LoggerInterface $paymentLogger,
        public readonly LoggerInterface $securityLogger,
        public readonly LoggerInterface $deprecationLogger,
        public readonly TestHandler $log,
        public readonly Environment $twig,
        public readonly HttpClientInterface $http,
        public readonly MessageBusInterface $bus,
    ) {}

    #[Route('/orders/{id<\d+>}', 'order', methods: ['GET', 'POST'])]
    #[Route(['en' => '/en/orders/{id}', 'fr' => '/fr/commandes/{id}'], 'localized_order')]
    #[Route('/account', 'account')]
    public function page(): Response
    {
        $result = ($this->work ?? static fn (): string => 'ok')($this);

        return $result instanceof Response ? $result : new Response('ok');
    }

    #[Route('/_wdt/styles', '_wdt_stylesheet')]
    #[Route('/_profiler', '_profiler_home')]
    public function toolbar(): Response
    {
        return new Response;
    }

    #[Route('/forbidden', 'forbidden')]
    public function forbidden(): never
    {
        throw new AccessDeniedHttpException;
    }

    #[AsCommand('app:import', 'Does what the test says')]
    public function import(SymfonyStyle $style, #[Argument] string $customer = ''): int
    {
        $result = ($this->work ?? throw new LogicException('The test must say what to do'))($this);

        return is_int($result) ? $result : 0;
    }

    #[AsCommand('cache:refresh-prices', 'The same, under a name that begins as those of Symfony')]
    public function refreshPrices(SymfonyStyle $style): int
    {
        return $this->import($style);
    }

    #[AsMessageHandler]
    public function invoice(Invoice $message): void
    {
        ($this->work ?? static fn (): null => null)($this, $message);
    }

    #[AsEventListener]
    public function afterResponse(TerminateEvent $event): void
    {
        $this->afterResponse?->__invoke($this);
    }
}
