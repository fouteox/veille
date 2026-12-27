<?php

declare(strict_types=1);

namespace App\MessageHandler;

use App\Message\SendInvoice;
use Symfony\Component\Messenger\Attribute\AsMessageHandler;
use Symfony\Component\Messenger\Exception\UnrecoverableMessageHandlingException;
use Symfony\Contracts\HttpClient\Exception\TransportExceptionInterface;
use Symfony\Contracts\HttpClient\HttpClientInterface;

#[AsMessageHandler]
final readonly class SendInvoiceHandler
{
    public function __construct(private HttpClientInterface $http) {}

    public function __invoke(SendInvoice $invoice): void
    {
        try {
            // Nothing listens there.
            $this->http->request('POST', 'http://127.0.0.1:1/invoices', ['json' => ['customer' => $invoice->customer]])->getContent();
        } catch (TransportExceptionInterface $error) {
            throw new UnrecoverableMessageHandlingException('No mail server', previous: $error);
        }
    }
}
