<?php

declare(strict_types=1);

namespace Veille\Recorders;

use Closure;
use GuzzleHttp\Promise\PromiseInterface;
use GuzzleHttp\Promise\RejectedPromise;
use Psr\Http\Message\RequestInterface;
use Psr\Http\Message\ResponseInterface;
use Psr\Http\Message\UriInterface;
use Veille\Entries\Entry;

/** A Guzzle middleware that times each request, from its departure to its response. */
final readonly class OutgoingRequestRecorder
{
    public function __construct(private EntryTracker $tracker) {}

    /**
     * @param  callable(RequestInterface, array<array-key, mixed>): PromiseInterface<ResponseInterface, mixed>  $handler
     * @return Closure(RequestInterface, array<array-key, mixed>): PromiseInterface<ResponseInterface, mixed>
     */
    public function __invoke(callable $handler): Closure
    {
        return fn (RequestInterface $request, array $options) => $this->send($handler, $request, $options);
    }

    /**
     * @param  callable(RequestInterface, array<array-key, mixed>): PromiseInterface<ResponseInterface, mixed>  $handler
     * @param  array<array-key, mixed>  $options
     * @return PromiseInterface<ResponseInterface, mixed>
     */
    private function send(callable $handler, RequestInterface $request, array $options): PromiseInterface
    {
        // The response may come during another entry: it belongs to the one that sent the request.
        $entry = $this->tracker->current;
        if ($entry === null) {
            return $handler($request, $options);
        }
        $sentAt = $entry->elapsedUs();
        $record = static function (int $status) use ($entry, $sentAt, $request): void {
            $entry->httpRequest($entry->elapsedUs() - $sentAt, self::host($request->getUri()), $status);
        };

        return $handler($request, $options)->then(
            static function (ResponseInterface $response) use ($record): ResponseInterface {
                $record($response->getStatusCode());

                return $response;
            },
            static function (mixed $reason) use ($record): RejectedPromise {
                $record(Entry::NO_RESPONSE);

                return new RejectedPromise($reason);
            },
        );
    }

    /** Only the host: the path and the parameters may name a customer or hold a key. */
    private static function host(UriInterface $uri): string
    {
        $port = $uri->getPort();

        return $uri->getHost().($port === null ? '' : ':'.$port);
    }
}
