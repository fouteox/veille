<?php

declare(strict_types=1);

namespace Veille\Symfony\Recorders;

use Monolog\Handler\Handler;
use Monolog\Level;
use Monolog\LogRecord;
use Override;
use Symfony\Component\HttpKernel\Exception\HttpExceptionInterface;
use Symfony\Component\Messenger\Exception\WrappedExceptionsInterface;
use Throwable;
use Veille\Masking\LogMasker;
use Veille\Recorders\EntryTracker;

/** The errors that the application logs, and the lines of its log. */
final class LogRecorder extends Handler
{
    /** Symfony and Doctrine tell all that they do there: only their warnings and errors say something about the application. */
    private const array CHANNELS_OF_SYMFONY = [
        'asset_mapper', 'browser', 'cache', 'chat', 'console', 'debug', 'desktop', 'doctrine', 'email', 'event', 'http_client',
        'key_management', 'lock', 'mailer', 'messenger', 'php', 'profiler', 'push', 'request', 'router', 'scheduler', 'security',
        'semaphore', 'sms', 'translation', 'workflow',
    ];

    /** A single request can have more of them than the lines that are kept. */
    private const string DEPRECATIONS = 'deprecation';

    /** How Symfony begins the line of an exception that stops a request. */
    private const string UNCAUGHT = 'Uncaught PHP Exception ';

    public function __construct(private readonly SafeTracker $tracker) {}

    #[Override]
    public function isHandling(LogRecord $record): bool
    {
        return $this->tracker->isRecording() && $record->channel !== self::DEPRECATIONS
            && ($record->level->value >= Level::Warning->value || ! in_array($record->channel, self::CHANNELS_OF_SYMFONY, true));
    }

    /** @return false the other handlers receive it too */
    #[Override]
    public function handle(LogRecord $record): bool
    {
        if ($this->isHandling($record)) {
            $this->tracker->record(static fn (EntryTracker $tracker) => self::logged($tracker, $record));
        }

        return false;
    }

    private static function logged(EntryTracker $tracker, LogRecord $record): void
    {
        $error = array_find($record->context, static fn (mixed $value): bool => $value instanceof Throwable);
        if ($error !== null && ($record->channel === 'console' || ($record->channel === 'messenger' && $error instanceof WrappedExceptionsInterface))) {
            // Symfony logs it before the application may decide that it is not an error, or gathers those of the handlers of
            // a message: see CommandRecorder and JobRecorder.
            return;
        }
        // The application may choose another channel for an exception.
        $isOfSymfony = $record->channel === 'request' || str_starts_with($record->message, self::UNCAUGHT);
        if ($error instanceof HttpExceptionInterface && $isOfSymfony) {
            if ($error->getStatusCode() < 500) {
                // A 404 or a 403. Any robot can cause thousands of them.
                return;
            }
            // Symfony puts there an exception to which the application gave a status.
            $cause = $error->getPrevious();
            $error = $cause?->getMessage() === $error->getMessage() ? $cause : $error;
        }
        $tracker->log($record->level->toPsrLogLevel(), LogMasker::fill($record->message, $record->context), $record->context, $error);
    }
}
