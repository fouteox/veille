<?php

declare(strict_types=1);

namespace Veille;

use GuzzleHttp\Promise\PromiseInterface;
use Psr\Http\Message\RequestInterface;
use Psr\Http\Message\ResponseInterface;
use Veille\Recorders\EntryTracker;
use Veille\Recorders\OutgoingRequestRecorder;

/**
 * Records the requests of packages that use Guzzle without the Http client of Laravel. To enable in
 * AppServiceProvider::boot(): Utils::setDefaultHandlerFactory(GuzzleHandler::create(...)).
 *
 * Veille does not do it by itself: Guzzle has a single factory per process, reserved for the application.
 * Setting one would silently replace that of the application.
 */
final class GuzzleHandler
{
    /**
     * The handler that Guzzle would have chosen, recorded.
     *
     * @param  array<string, mixed>  $options
     * @param  callable(): (callable(RequestInterface, array<array-key, mixed>): PromiseInterface<ResponseInterface, mixed>)  $default
     * @return callable(RequestInterface, array<array-key, mixed>): PromiseInterface<ResponseInterface, mixed>
     */
    public static function create(array $options, callable $default): callable
    {
        $handler = $default();
        if (! app()->bound(EntryTracker::class)) {
            return $handler;
        }
        $recorded = new OutgoingRequestRecorder(app(EntryTracker::class))($handler);

        // Laravel sets this option on the requests of its own client, which are already recorded.
        return static fn (RequestInterface $request, array $options): PromiseInterface => isset($options['laravel_data'])
            ? $handler($request, $options)
            : $recorded($request, $options);
    }
}
