<?php

declare(strict_types=1);

namespace Veille\Recorders;

use Illuminate\Contracts\Debug\ExceptionHandler;
use Illuminate\Log\Events\MessageLogged;
use Throwable;

/** The exceptions that the application reports, the errors it logs, and the lines of its log that precede them. */
final readonly class ExceptionRecorder
{
    /** Levels of the log that announce an error. */
    private const array ERRORS = ['error', 'critical', 'alert', 'emergency'];

    public function __construct(private EntryTracker $tracker) {}

    public function register(SafeDispatcher $events): void
    {
        $events->listen(MessageLogged::class, $this->logged(...));
    }

    public function follow(ExceptionHandler $handler): void
    {
        if (method_exists($handler, 'reportable')) {
            $handler->reportable(function (Throwable $error): void {
                rescue(fn () => $this->tracker->report($error), report: false);
            });
        }
    }

    private function logged(MessageLogged $event): void
    {
        if (in_array($event->level, self::ERRORS, true)) {
            // Laravel also logs each exception that is reported. Already known, it counts only once.
            $error = array_find($event->context, static fn (mixed $value): bool => $value instanceof Throwable);
            if ($error instanceof Throwable) {
                $this->tracker->report($error);
            } else {
                $this->tracker->logError($event->level, $event->message);
            }
        }
        // After its own error, which it does not precede.
        $this->tracker->log($event->level, $event->message);
    }
}
