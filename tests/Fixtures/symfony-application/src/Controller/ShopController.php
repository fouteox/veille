<?php

declare(strict_types=1);

namespace App\Controller;

use App\Message\SendInvoice;
use Doctrine\DBAL\Connection;
use LogicException;
use Psr\Log\LoggerInterface;
use Symfony\Bundle\FrameworkBundle\Controller\AbstractController;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpFoundation\StreamedResponse;
use Symfony\Component\Messenger\MessageBusInterface;
use Symfony\Component\Routing\Attribute\Route;

/** Copied into a new application, which has nothing else. */
final class ShopController extends AbstractController
{
    #[Route('/orders', 'orders')]
    public function orders(Connection $database): Response
    {
        return $this->render('orders.html.twig', ['database' => $database]);
    }

    #[Route('/orders/{id}', 'order')]
    public function order(int $id, LoggerInterface $logger): never
    {
        $logger->info('Order {id} opened', ['id' => $id]);
        throw new LogicException("Order $id is locked");
    }

    #[Route('/pay/{customer}', 'pay')]
    public function pay(string $customer, MessageBusInterface $bus): Response
    {
        $bus->dispatch(new SendInvoice($customer));

        return new Response('Paid');
    }

    #[Route('/memory', 'memory')]
    public function memory(): Response
    {
        // Without a limit, the system would kill PHP.
        ini_set('memory_limit', '64M');

        return new Response(str_repeat('x', 1 << 30));
    }

    #[Route('/exit', 'exit')]
    public function leave(): never
    {
        http_response_code(202);
        exit;
    }

    #[Route('/stream', 'stream')]
    public function download(): Response
    {
        return new StreamedResponse(static function (): never {
            echo str_repeat('x', 1 << 16);
            flush();
            throw new LogicException('The disk is gone');
        });
    }
}
