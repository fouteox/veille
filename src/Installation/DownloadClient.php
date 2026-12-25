<?php

declare(strict_types=1);

namespace Veille\Installation;

use Illuminate\Http\Client\Factory;
use Illuminate\Http\Client\PendingRequest;
use Illuminate\Support\Arr;
use Illuminate\Support\Facades\Http;

/**
 * Another client than the one of the application, whose global settings and middleware could send a token, or accept
 * any certificate for a program that will run.
 */
final class DownloadClient extends Factory
{
    /** Only the proxy and the certificate authority of the application can be needed here too. */
    #[\Override]
    protected function newPendingRequest(): PendingRequest
    {
        $settings = Arr::only(Http::createPendingRequest()->getOptions(), ['proxy', 'verify']);

        return parent::newPendingRequest()->withOptions(array_filter($settings, static fn (mixed $setting): bool => $setting !== false));
    }
}
