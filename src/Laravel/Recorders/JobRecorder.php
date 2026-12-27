<?php

declare(strict_types=1);

namespace Veille\Laravel\Recorders;

use Illuminate\Contracts\Foundation\Application;
use Illuminate\Contracts\Queue\Job;
use Illuminate\Database\DatabaseTransactionsManager;
use Illuminate\Database\Eloquent\ModelNotFoundException;
use Illuminate\Foundation\Console\QueuedCommand;
use Illuminate\Log\Context\Events\ContextDehydrating;
use Illuminate\Queue\Events\JobAttempted;
use Illuminate\Queue\Events\JobExceptionOccurred;
use Illuminate\Queue\Events\JobFailed;
use Illuminate\Queue\Events\JobProcessed;
use Illuminate\Queue\Events\JobProcessing;
use Illuminate\Queue\Events\JobRetryRequested;
use Illuminate\Queue\Events\JobTimedOut;
use Illuminate\Queue\Jobs\JobName;
use Illuminate\Queue\Jobs\SyncJob;
use Illuminate\Queue\TimeoutExceededException;
use Illuminate\Support\Facades\Context;
use Throwable;
use Veille\Entries\EntryKind;
use Veille\Entries\TraceContext;
use Veille\Masking\MessageMasker;
use Veille\Recorders\EntryTracker;

/** Each attempt of a queued job, in the trace of the entry that dispatched it. */
final readonly class JobRecorder
{
    /** Hidden in the context of Laravel, which goes with the queued jobs and the scheduled commands. */
    public const string CONTEXT = 'veille';

    private const string QUEUED_AT = 'queuedAt';

    /** Added to the payload of a failed job that is sent again, which keeps the date of its first dispatch. */
    private const string RETRIED_AT = 'veille:retriedAt';

    private const string UNKNOWN = 'Job';

    public function __construct(
        private EntryTracker $tracker,
        private Application $app,
    ) {}

    public function register(SafeDispatcher $events): void
    {
        $events->listen(ContextDehydrating::class, $this->dispatching(...));
        $events->listen(JobProcessing::class, $this->processing(...));
        $events->listen(JobProcessed::class, fn (JobProcessed $event) => $this->finished($event->job));
        $events->listen(JobExceptionOccurred::class, fn (JobExceptionOccurred $event) => $this->finished($event->job, $event->exception));
        $events->listen(JobAttempted::class, $this->attempted(...));
        $events->listen(JobFailed::class, $this->failed(...));
        $events->listen(JobTimedOut::class, $this->timedOut(...));
        $events->listen(JobRetryRequested::class, $this->retried(...));
    }

    private function dispatching(ContextDehydrating $event): void
    {
        $event->context->addHidden(self::CONTEXT, [
            self::QUEUED_AT => $this->inTransaction() ? null : microtime(true),
            ...$this->tracker->context()?->toArray() ?? [],
        ]);
    }

    private function processing(JobProcessing $event): void
    {
        $job = $event->job;
        // Neither done nor failed, it goes back to its queue, even if its worker dies.
        $isRequeued = $job instanceof SyncJob ? null : static fn (): bool => ! $job->isDeleted() && ! $job->hasFailed();
        if (! $this->tracker->interruptFor($job, $isRequeued)) {
            return;
        }
        /** @var array<string, mixed> $payload read once: Laravel walks the calls of PHP each time */
        $payload = $job->payload();
        $context = Context::getHidden(self::CONTEXT);
        $entry = $this->tracker->begin(EntryKind::Job, self::name($payload), TraceContext::fromArray($context));
        if ($job instanceof SyncJob) {
            return;
        }
        $attempt = $job->attempts();
        $readyAt = $attempt === 1 ? self::readyAt($payload, $context) : null;
        $entry->fromQueue(MessageMasker::queue($job->getQueue()), $attempt, $readyAt);
    }

    /**
     * Since when a worker could take this job, in Unix seconds. Once it is back in its queue, nothing says it.
     *
     * @param  array<string, mixed>  $payload
     */
    private static function readyAt(array $payload, mixed $context): ?float
    {
        if (isset($payload['retry_of'])) {
            // Sent again by the dashboard of Horizon, which does not announce it.
            return null;
        }
        $retriedAt = $payload[self::RETRIED_AT] ?? null;
        if (is_float($retriedAt)) {
            return $retriedAt;
        }
        $queuedAt = is_array($context) ? $context[self::QUEUED_AT] ?? null : null;
        $delay = is_int($payload['delay'] ?? null) ? $payload['delay'] : 0;

        return is_float($queuedAt) ? $queuedAt + $delay : null;
    }

    /** "queue:retry" sends the same payload again. */
    private function retried(JobRetryRequested $event): void
    {
        $event->job->payload = json_encode([...$event->payload(), self::RETRIED_AT => microtime(true)], JSON_THROW_ON_ERROR);
    }

    private function finished(Job $job, ?Throwable $error = null): void
    {
        if (! $this->tracker->isRunning($job)) {
            return;
        }
        // Without its model, a job cannot be read, then its failed() method cannot either: this is one failure.
        $known = $error instanceof ModelNotFoundException && $job->hasFailed() ? $this->tracker->current?->error() : null;
        if ($error !== null) {
            $known?->class === $error::class ? $this->tracker->settle($error) : $this->tracker->report($error);
        }
        $entry = $this->tracker->resume($error !== null || $job->hasFailed() ? 500 : 200);
        // A synchronous job goes back to the entry that dispatched it.
        if (! $job instanceof SyncJob) {
            $this->tracker->follow($entry);
        }
    }

    /**
     * The worker always announces the end of an attempt, after what the job deferred. It is the only end when
     * the failed() method of the job throws, or when the failure cannot be written in the database.
     */
    private function attempted(JobAttempted $event): void
    {
        $this->finished($event->job, $event->exception);
        if ($event->job instanceof SyncJob || ! $this->tracker->isFollowingUp()) {
            return;
        }
        if ($event->exception !== null) {
            // Still unknown when it comes from another listener of JobProcessed.
            $this->tracker->report($event->exception);
            $this->tracker->settle($event->exception);
        }
        $this->tracker->closeFollowUp();
    }

    /**
     * $this->fail($error) does not interrupt the job: its exception comes only this way. A timeout is also
     * announced by JobTimedOut, right after.
     */
    private function failed(JobFailed $event): void
    {
        if ($this->tracker->isRunning($event->job) && ! $event->exception instanceof TimeoutExceededException) {
            $this->tracker->report($event->exception);
        }
    }

    /** Laravel kills the worker right after. */
    private function timedOut(JobTimedOut $event): void
    {
        $this->tracker->abort($event->job, TimeoutExceededException::forJob($event->job));
    }

    /** Laravel may hold a job until the end of the transaction, with a payload that is already written. */
    private function inTransaction(): bool
    {
        $transactions = $this->app->resolved('db.transactions') ? $this->app->make('db.transactions') : null;

        return $transactions instanceof DatabaseTransactionsManager && $transactions->callbackApplicableTransactions()->isNotEmpty();
    }

    /**
     * Laravel wraps its listeners, notifications and mails in a common class. Their real name is the display
     * name, which the application may also fill with its data: only the name of a class is kept, or that of the
     * command given to Artisan::queue(), without its arguments.
     *
     * @param  array<string, mixed>  $payload
     */
    private static function name(array $payload): string
    {
        $job = is_string($payload['job'] ?? null) ? $payload['job'] : '';
        $class = JobName::resolveClassName($job, $payload);
        if ($class === QueuedCommand::class && preg_match('/^[\w:.-]++(?=\s|$)/', JobName::resolve($job, $payload), $match) === 1) {
            return 'artisan '.$match[0];
        }

        return array_find(
            [JobName::resolve($job, $payload), $class],
            static fn (string $name): bool => preg_match('/^[a-zA-Z0-9_\\\\]+$/D', $name) === 1 && class_exists($name),
        ) ?? self::UNKNOWN;
    }
}
