<?php

declare(strict_types=1);

namespace Veille\Recorders;

use Illuminate\Foundation\Events\Terminating;
use Illuminate\Foundation\Http\Events\RequestHandled;
use Illuminate\Http\Request;
use Illuminate\Routing\Events\RouteMatched;
use Illuminate\Routing\Router;
use Laravel\Octane\Events\RequestReceived;
use Laravel\Octane\Events\RequestTerminated;
use Laravel\Octane\Events\WorkerErrorOccurred;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Exception\HttpException;
use Veille\Entries\EntryKind;

/** HTTP requests, with PHP-FPM or Octane. */
final readonly class RequestRecorder
{
    private const string UNMATCHED = 'HTTP (unmatched route)';

    public function __construct(private EntryTracker $tracker) {}

    public function register(SafeDispatcher $events): void
    {
        $events->listen(RequestReceived::class, fn (RequestReceived $event) => $this->received($event->request));
        $events->listen(RequestTerminated::class, fn () => $this->tracker->closeFollowUp());
        $events->listen(WorkerErrorOccurred::class, $this->interrupted(...));
        $events->listen(RouteMatched::class, $this->matched(...));
        $events->listen(RequestHandled::class, $this->handled(...));
        $events->listen(Terminating::class, $this->terminating(...));
    }

    /** A request starts before its route is known, with the boot of Laravel and the global middleware. */
    public function received(Request $request): void
    {
        $this->tracker->reset();
        $this->begin(self::UNMATCHED, $request);
    }

    private function matched(RouteMatched $event): void
    {
        $entry = $this->tracker->current;
        if ($entry === null) {
            $this->tracker->reset();
            $this->begin(self::label($event), $event->request);
        } elseif ($this->awaitsRoute()) {
            // From now on, a route called by the application belongs to the entry that calls it.
            $entry->label = self::label($event);
        }
    }

    private function handled(RequestHandled $event): void
    {
        $this->tracker->status = $event->response->getStatusCode();
        $unmatched = $this->tracker->current === null || $this->awaitsRoute();
        if ($unmatched && $this->tracker->current?->hasException() !== true && app()->isDownForMaintenance()) {
            // The application is stopped on purpose. Laravel reports nothing either. What fails for those who may go
            // through is still a failure, and a command may ask for a page.
            $this->tracker->discard();

            return;
        }
        if ($this->tracker->current === null) {
            $this->begin(self::UNMATCHED, $event->request);
        }
        // A 404, a 401 or a 422 comes with an exception too, but is not an error. Those that the application
        // reports come through its exception handler.
        if ($this->tracker->status >= 500 && isset($event->response->exception)) {
            $error = $event->response->exception;
            $cause = $error->getPrevious();
            // Laravel puts an error of its start in an HttpException of its own, always thrown at the same place.
            $this->tracker->report($error::class === HttpException::class && $cause?->getMessage() === $error->getMessage() ? $cause : $error);
        }
    }

    /** The response failed on its way, like a stream. Octane announces neither its end nor that of the request. */
    private function interrupted(WorkerErrorOccurred $event): void
    {
        $this->tracker->report($event->exception);
        $this->tracker->isFollowingUp() ? $this->tracker->closeFollowUp() : $this->tracker->finish(500);
    }

    private function terminating(): void
    {
        // Nobody waits for the end of a command: what it still does belongs to it.
        if ($this->tracker->current?->kind === EntryKind::Request && ! $this->tracker->isFollowingUp()) {
            // The response is gone. What the application still does has not delayed it.
            $this->tracker->follow($this->tracker->finish($this->tracker->status));
        }
    }

    /** The current entry is a request that has no route yet. */
    private function awaitsRoute(): bool
    {
        return $this->tracker->current?->label === self::UNMATCHED && ! $this->tracker->isFollowingUp();
    }

    private function begin(string $label, Request $request): void
    {
        $startedAt = $request->server('REQUEST_TIME_FLOAT');
        $this->tracker->begin(EntryKind::Request, $label, startedAt: is_numeric($startedAt) ? (float) $startedAt : null);
    }

    private static function label(RouteMatched $event): string
    {
        $method = $event->request->getMethod();

        // Any other method comes from the client: it is not copied.
        return (in_array($method, Router::$verbs, true) ? $method : 'HTTP').' /'.ltrim($event->route->uri(), '/');
    }
}
