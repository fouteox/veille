<?php

declare(strict_types=1);

namespace Veille\Symfony\Recorders;

use Closure;
use Override;
use Symfony\Component\EventDispatcher\EventSubscriberInterface;
use Symfony\Component\HttpFoundation\RequestStack;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Event\ExceptionEvent;
use Symfony\Component\HttpKernel\Event\FinishRequestEvent;
use Symfony\Component\HttpKernel\Event\KernelEvent;
use Symfony\Component\HttpKernel\Event\RequestEvent;
use Symfony\Component\HttpKernel\Event\ResponseEvent;
use Symfony\Component\HttpKernel\Event\TerminateEvent;
use Symfony\Component\HttpKernel\Exception\HttpExceptionInterface;
use Symfony\Component\HttpKernel\KernelEvents;
use Throwable;
use Veille\Entries\EntryKind;
use Veille\Entries\RouteLabel;
use Veille\Recorders\EntryTracker;
use Veille\Symfony\RoutePaths;

/** HTTP requests, whether the process serves one or many. */
final class RequestRecorder implements EventSubscriberInterface
{
    private const int FIRST = 4096;

    private const int LAST = -4096;

    /** The router of Symfony has the priority 32. */
    private const int AFTER_ROUTER = 31;

    private const array METHODS = ['GET', 'HEAD', 'POST', 'PUT', 'PATCH', 'DELETE', 'OPTIONS', 'QUERY'];

    /** The toolbar and the profiler ask for their own pages. */
    private const string PROFILER = '~^_(profiler|wdt)~';

    /** What the request in progress threw. Its response says whether it is an error: a 404 comes with an exception too. */
    private ?Throwable $thrown = null;

    /** When it was thrown, in microseconds since the start of the request. */
    private ?int $thrownUs = null;

    /** When the request in progress got its response, in microseconds since its start, if nothing told yet that it was sent. */
    private ?int $answeredUs = null;

    public function __construct(private readonly SafeTracker $tracker, private readonly RequestStack $requests, private readonly RoutePaths $paths) {}

    #[Override]
    public static function getSubscribedEvents(): array
    {
        return [
            KernelEvents::REQUEST => [['received', self::FIRST], ['routed', self::AFTER_ROUTER]],
            KernelEvents::EXCEPTION => ['threw', self::FIRST],
            KernelEvents::RESPONSE => ['responded', self::LAST],
            KernelEvents::FINISH_REQUEST => ['left', self::LAST],
            KernelEvents::TERMINATE => [['sent', self::FIRST], ['terminated', self::LAST]],
        ];
    }

    /** A request starts before its route is known, with the boot of Symfony. */
    public function received(RequestEvent $event): void
    {
        $this->onOutermost($event, function (EntryTracker $tracker) use ($event): void {
            // A command or a job may ask the kernel for a page.
            if ($tracker->current !== null && ! self::isRequest($tracker)) {
                return;
            }
            // A listener failed instead of answering its exception, but the worker goes on, maybe much later.
            $this->fail($tracker);
            $startedAt = $event->getRequest()->server->get('REQUEST_TIME_FLOAT');
            if ($this->answeredUs !== null) {
                // The cache of Symfony asks for a page, then for its fragments with the same start, and sends them together.
                // When it already has the page, it does not tell the end: in a worker, the next request may come much later.
                $tracker->finish($tracker->status, $this->answeredUs);
                $startedAt = null;
                $this->answeredUs = null;
            }
            $tracker->reset();
            $tracker->begin(EntryKind::Request, RouteLabel::UNMATCHED, startedAt: is_numeric($startedAt) ? (float) $startedAt : null);
        });
    }

    public function routed(RequestEvent $event): void
    {
        $this->onRequest($event, function (EntryTracker $tracker) use ($event): void {
            $request = $event->getRequest();
            $route = $request->attributes->get('_route');
            if ($tracker->current?->label !== RouteLabel::UNMATCHED || ! is_string($route)) {
                return;
            }
            if (preg_match(self::PROFILER, $route) === 1) {
                $tracker->discard();

                return;
            }
            $path = $this->paths->of($route, $request->attributes->get('_locale'));
            if ($path !== null) {
                $tracker->current->label = RouteLabel::of($request->getMethod(), self::METHODS, $path);
            }
        });
    }

    /** Before the application turns this exception into another one, or into a response. */
    public function threw(ExceptionEvent $event): void
    {
        $this->onRequest($event, function (EntryTracker $tracker) use ($event): void {
            $error = $event->getThrowable();
            if ($this->thrown !== null && ! $error instanceof HttpExceptionInterface) {
                // A listener failed instead of answering the first one. If it fails again, nothing else comes.
                $tracker->report($error);
            }
            $this->thrown = $error;
            $this->thrownUs = $tracker->current?->elapsedUs();
        });
    }

    public function responded(ResponseEvent $event): void
    {
        $this->onRequest($event, fn (EntryTracker $tracker) => $this->answer($tracker, $event->getResponse()));
    }

    /** Without a response, the exception goes on to the error handler of PHP: nothing else may come. */
    public function left(FinishRequestEvent $event): void
    {
        $this->onRequest($event, $this->fail(...));
    }

    /** The response is gone. What the application still does has not delayed it. */
    public function sent(TerminateEvent $event): void
    {
        $this->onRequest($event, function (EntryTracker $tracker) use ($event): void {
            if ($tracker->isFollowingUp()) {
                return;
            }
            if ($this->answeredUs === null) {
                // A listener of the application fails for every response: Symfony sends its error page, but does not call the listeners that follow.
                $this->answer($tracker, $event->getResponse());
            }
            $this->answeredUs = null;
            $tracker->follow($tracker->finish($tracker->status));
        });
    }

    public function terminated(KernelEvent $event): void
    {
        $this->onOutermost($event, static fn (EntryTracker $tracker) => $tracker->closeFollowUp());
    }

    private function fail(EntryTracker $tracker): void
    {
        if ($this->thrown === null) {
            return;
        }
        $tracker->report($this->thrown);
        $this->thrown = null;
        if (! $tracker->isFollowingUp()) {
            $tracker->finish(500, $this->thrownUs);
        }
    }

    private function answer(EntryTracker $tracker, Response $response): void
    {
        $this->answeredUs = $tracker->current?->elapsedUs();
        $tracker->status = $response->getStatusCode();
        if ($tracker->status >= 500 && $this->thrown !== null) {
            $tracker->report($this->thrown);
        }
        $this->thrown = null;
    }

    /** @param Closure(EntryTracker): mixed $record called unless a command or a job asked for this page */
    private function onRequest(KernelEvent $event, Closure $record): void
    {
        $this->onOutermost($event, static fn (EntryTracker $tracker) => self::isRequest($tracker) ? $record($tracker) : null);
    }

    /** @param Closure(EntryTracker): mixed $record called unless another request asked for this one, whatever its type says */
    private function onOutermost(KernelEvent $event, Closure $record): void
    {
        if (in_array($this->requests->getMainRequest(), [null, $event->getRequest()], true)) {
            $this->tracker->record($record);
        }
    }

    private static function isRequest(EntryTracker $tracker): bool
    {
        return $tracker->current?->kind === EntryKind::Request;
    }
}
