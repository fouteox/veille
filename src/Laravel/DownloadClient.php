<?php

declare(strict_types=1);

namespace Veille\Laravel;

use Illuminate\Http\Client\Factory;
use Illuminate\Http\Client\PendingRequest;
use Illuminate\Support\Arr;
use Illuminate\Support\Facades\Http;
use RuntimeException;

/**
 * Another client than the one of the application, whose global settings and middleware could send a token, or accept
 * any certificate for a program that will run.
 */
final class DownloadClient extends Factory
{
    public function download(string $url): string
    {
        $response = $this->createPendingRequest()->connectTimeout(10)->timeout(300)->retry(3, 1000, throw: false)->get($url);

        return $response->successful() ? $response->body() : throw new RuntimeException("$url: HTTP status {$response->status()}.");
    }

    /** Only the proxy and the certificate authority of the application can be needed here too. */
    #[\Override]
    protected function newPendingRequest(): PendingRequest
    {
        $settings = Arr::only(Http::createPendingRequest()->getOptions(), ['proxy', 'verify']);

        return parent::newPendingRequest()->withOptions(array_filter($settings, static fn (mixed $setting): bool => $setting !== false));
    }
}
