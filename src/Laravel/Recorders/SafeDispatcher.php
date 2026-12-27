<?php

declare(strict_types=1);

namespace Veille\Laravel\Recorders;

use Illuminate\Contracts\Events\Dispatcher;
use Throwable;

/** Listens to the events of Laravel. A failure of Veille never reaches the application. */
final readonly class SafeDispatcher
{
    public function __construct(private Dispatcher $events) {}

    /**
     * @template T of object
     *
     * @param  class-string<T>  $event
     * @param  callable(T): mixed  $listener
     */
    public function listen(string $event, callable $listener): void
    {
        $this->events->listen($event, static function (object $event) use ($listener): void {
            try {
                /** @var T $event */
                $listener($event);
            } catch (Throwable) {
            }
        });
    }
}
