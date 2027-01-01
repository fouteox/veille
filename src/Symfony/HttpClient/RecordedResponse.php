<?php

declare(strict_types=1);

namespace Veille\Symfony\HttpClient;

use Closure;
use Generator;
use Override;
use Symfony\Component\HttpClient\Response\StreamableInterface;
use Symfony\Component\HttpClient\Response\StreamWrapper;
use Symfony\Contracts\HttpClient\ChunkInterface;
use Symfony\Contracts\HttpClient\Exception\TransportExceptionInterface;
use Symfony\Contracts\HttpClient\ResponseInterface;
use Symfony\Contracts\HttpClient\ResponseStreamInterface;
use Veille\Entries\Entry;
use Veille\Symfony\Recorders\SafeTracker;

/**
 * Records its request as soon as the application reads the response, which an exception may keep until the end of the
 * entry, or else when the application drops it, or the PHP stream that reads it.
 */
final class RecordedResponse implements ResponseInterface, StreamableInterface
{
    private bool $isDone = false;

    /** The last thing known of this response is that it did not come, or not in time. */
    private bool $isFailing = false;

    public function __construct(
        public readonly ResponseInterface $response,
        private readonly SafeTracker $tracker,
        private readonly Entry $entry,
        private readonly int $sentAt,
    ) {}

    #[Override]
    public function getStatusCode(): int
    {
        return $this->read($this->response->getStatusCode(...));
    }

    #[Override]
    public function getHeaders(bool $throw = true): array
    {
        return $this->read(fn (): array => $this->response->getHeaders($throw));
    }

    #[Override]
    public function getContent(bool $throw = true): string
    {
        return $this->read(fn (): string => $this->response->getContent($throw));
    }

    /** @return array<array-key, mixed> */
    #[Override]
    public function toArray(bool $throw = true): array
    {
        return $this->read(fn (): array => $this->response->toArray($throw));
    }

    /** @return resource */
    #[Override]
    public function toStream(bool $throw = true)
    {
        if ($throw) {
            $this->getHeaders();
        }
        $stream = $this->response instanceof StreamableInterface ? $this->response->toStream(false) : StreamWrapper::createResource($this->response);
        // The stream reads the response by itself: this object lives as long as it, then records.
        stream_context_set_options($stream, ['veille' => ['response' => $this]]);

        return $stream;
    }

    #[Override]
    public function cancel(): void
    {
        // A client that tries again cancels the response that failed.
        if ($this->isFailing) {
            $this->record();
        }
        $this->response->cancel();
    }

    #[Override]
    public function getInfo(?string $type = null): mixed
    {
        return $this->response->getInfo($type);
    }

    /** Symfony waits for the answer of a dropped response, and throws its error. */
    public function __destruct()
    {
        if ($this->isFailing) {
            // The application was told that it did not come in time, and waits no more.
            $this->record();
        } elseif (! $this->isDone && method_exists($this->response, '__destruct')) {
            $this->read($this->response->__destruct(...));
        }
    }

    /**
     * @param  array<int, self>  $recorded  those of the application that are recorded, by the id of what they wrap
     * @return Generator<ResponseInterface, ChunkInterface>
     */
    public static function stream(ResponseStreamInterface $chunks, array $recorded): Generator
    {
        foreach ($chunks as $response => $chunk) {
            $own = $recorded[spl_object_id($response)] ?? null;
            if ($own !== null) {
                $own->isFailing = $chunk->getError() !== null;
                if (! $own->isFailing) {
                    $own->record();
                }
            }
            yield $own ?? $response => $chunk;
        }
    }

    /**
     * @template T
     *
     * @param  Closure(): T  $read
     * @return T
     */
    private function read(Closure $read): mixed
    {
        $this->isFailing = false;
        try {
            return $read();
        } catch (TransportExceptionInterface $error) {
            $this->isFailing = true;
            throw $error;
        } finally {
            $this->record();
        }
    }

    private function record(): void
    {
        if ($this->isDone) {
            return;
        }
        $this->tracker->record(function (): void {
            // Once: each call asks curl for everything it knows.
            $info = (array) $this->response->getInfo();
            // An application that reads the response as it comes may stop at its error.
            $hasFailed = ($this->isFailing || isset($info['error'])) && ($info['canceled'] ?? false) !== true;
            $status = $hasFailed ? Entry::NO_RESPONSE : $info['http_code'] ?? 0;
            if (! is_int($status) || $status < 200) {
                // Not answered yet, or canceled by the application.
                return;
            }
            $this->isDone = true;
            // The application may read it long after it came.
            $seconds = $hasFailed ? null : $info['starttransfer_time'] ?? null;
            $durationUs = is_float($seconds) && $seconds > 0 ? (int) ($seconds * 1e6) : $this->entry->elapsedUs() - $this->sentAt;
            $this->entry->httpRequest($durationUs, self::host($info['original_url'] ?? $info['url'] ?? null), $status);
        });
    }

    /** Only the host: the path and the parameters may name a customer or hold a key. */
    private static function host(mixed $url): string
    {
        $url = is_string($url) ? parse_url($url) : false;

        return $url === false ? '' : ($url['host'] ?? '').(isset($url['port']) ? ":$url[port]" : '');
    }
}
