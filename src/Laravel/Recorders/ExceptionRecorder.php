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
