<?php

declare(strict_types=1);

namespace Veille\Symfony\HttpClient;

use Override;
use Symfony\Component\HttpClient\DecoratorTrait;
use Symfony\Component\HttpClient\Response\ResponseStream;
use Symfony\Contracts\HttpClient\HttpClientInterface;
use Symfony\Contracts\HttpClient\ResponseInterface;
use Symfony\Contracts\HttpClient\ResponseStreamInterface;
use Symfony\Contracts\Service\ResetInterface;
use Veille\Symfony\Recorders\SafeTracker;

/** Around what sends the requests of every client: each try of one that is sent again counts. */
final class RecordedHttpClient implements HttpClientInterface, ResetInterface
{
    use DecoratorTrait;

    public function __construct(HttpClientInterface $client, private readonly SafeTracker $tracker)
    {
        $this->client = $client;
    }

    /** @param array<array-key, mixed> $options */
    #[Override]
    public function request(string $method, string $url, array $options = []): ResponseInterface
    {
        // The response may come during another entry: it belongs to the one that sent the request.
        $entry = $this->tracker->current();
        $sentAt = $entry?->elapsedUs();
        $response = $this->client->request($method, $url, $options);

        return $entry === null ? $response : new RecordedResponse($response, $this->tracker, $entry, $sentAt);
    }

    #[Override]
    public function stream(ResponseInterface|iterable $responses, ?float $timeout = null): ResponseStreamInterface
    {
        $sent = [];
        $recorded = [];
        foreach ($responses instanceof ResponseInterface ? [$responses] : $responses as $response) {
            if ($response instanceof RecordedResponse) {
                $recorded[spl_object_id($response->response)] = $response;
                $response = $response->response;
            }
            $sent[] = $response;
        }
        $chunks = $this->client->stream($sent, $timeout);

        return $recorded === [] ? $chunks : new ResponseStream(RecordedResponse::stream($chunks, $recorded));
    }
}
