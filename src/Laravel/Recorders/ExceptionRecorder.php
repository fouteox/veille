<?php

declare(strict_types=1);

namespace Veille\Laravel\Recorders;

use Illuminate\Contracts\Debug\ExceptionHandler;
use Illuminate\Log\Events\MessageLogged;
use Throwable;
use Veille\Recorders\EntryTracker;

/** The exceptions that the application reports, the errors it logs, and the lines of its log. */
final readonly class ExceptionRecorder
{
    /** Levels of the log that announce an error. */
    private const array ERRORS = ['error', 'critical', 'alert', 'emergency'];

    /** Between Laravel, which logs a deprecation, and this class. */
    private const int CALLS_OF_A_DEPRECATION = 16;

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
        // Laravel accepts a level in capitals.
        $level = strtolower($event->level);
        if ($level === 'warning' && self::isDeprecation()) {
            return;
        }
        if (in_array($level, self::ERRORS, true)) {
            // Laravel also logs each exception that is reported. Already known, it counts only once.
            $error = array_find($event->context, static fn (mixed $value): bool => $value instanceof Throwable);
            if ($error instanceof Throwable) {
                $this->tracker->report($error);
            } else {
                $this->tracker->logError($level, $event->message);
            }
        }
        // After its own error, which it does not precede.
        $this->tracker->log($level, $event->message, $event->context);
    }

    /**
     * Laravel logs each deprecation of PHP, by default to a channel that writes nothing. A single request can have more
     * of them than the lines that are kept. The event does not say its channel: only its callers tell.
     */
    private static function isDeprecation(): bool
    {
        $calls = array_column(debug_backtrace(DEBUG_BACKTRACE_IGNORE_ARGS, self::CALLS_OF_A_DEPRECATION), 'function');

        return in_array('handleDeprecationError', $calls, true);
    }
}
