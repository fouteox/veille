<?php

declare(strict_types=1);

namespace Veille\Recorders;

use Closure;
use Throwable;
use Veille\Entries\Entry;
use Veille\Entries\EntryKind;
use Veille\Entries\Origin;
use Veille\Entries\ScheduleAnnouncement;
use Veille\Entries\TraceContext;
use Veille\Transport;
use WeakMap;
use WeakReference;

/** The entry in progress, those it interrupts, and what still runs once an entry is finished. */
final class EntryTracker
{
    private const int MAX_DEPTH = 16;

    /** Levels of the log that announce an error. */
    private const array ERRORS = ['error', 'critical', 'alert', 'emergency'];

    /** The last one of this process, for shutdown.php, which knows no container. */
    private static ?self $last = null;

    public private(set) ?Entry $current = null;

    /** Status of the request or command in progress, for a process that ends there. */
    public int $status = 200;

    /** @var list<array{object, ?Entry, ?Closure(): bool}> jobs, tasks and command in progress, each with the entry it interrupts */
    private array $interrupted = [];

    /**
     * The current entry, when it comes after a finished response or job: defer(), terminating() or the
     * terminate() method of a middleware. It is sent only if it reports an error. At once for an exception:
     * if nothing catches it, the framework fails to show its page and nothing runs any more.
     */
    private ?Entry $followUp = null;

    private int $followUpsLeft = 0;

    /**
     * What each follow-up in progress replaced: the entry that called a worker of the queue, which may itself follow another one.
     *
     * @var list<array{?Entry, ?Entry, int}>
     */
    private array $callers = [];

    /** @var WeakMap<Throwable, true> exceptions of an entry that is sent, or will be */
    private readonly WeakMap $reported;

    /** @var ?WeakReference<Throwable> that of a job or task which is over, until another entry begins */
    private ?WeakReference $settled = null;

    /** The last one that ended, for the line that the framework then writes about the error of a job or task. */
    private ?Entry $finished = null;

    private bool $processEnding = false;

    /** Created by the first line: most applications send none. */
    private ?Journal $journal = null;

    /**
     * @param  Closure(): array<array-key, mixed>  $settings  those of config/veille.php, read each time: the application may change them
     * @param  Closure(): int  $user  the fingerprint of the user, 0 when there is none, or when the application has not loaded it
     */
    public function __construct(
        private readonly Transport $transport,
        private readonly Origin $origin,
        private readonly Closure $settings,
        private readonly Closure $user,
    ) {
        $this->reported = new WeakMap;
        self::$last = $this;
    }

    public function begin(EntryKind $kind, string $label, ?TraceContext $trace = null, ?float $startedAt = null): Entry
    {
        $this->settled = $this->finished = null;

        return $this->current = new Entry($kind, $label, $trace ?? TraceContext::start($this->samplePercent()), $this->origin, $startedAt);
    }

    /** Nothing in progress goes on: another request starts. */
    public function reset(): void
    {
        $this->closeFollowUp();
        $this->interrupted = $this->callers = [];
        $this->status = 200;
    }

    /** What the jobs and commands started by the current entry must know. */
    public function context(): ?TraceContext
    {
        $this->identifyUser();

        return $this->current?->context();
    }

    /**
     * A job, task or command interrupts the current entry. False when too many are nested.
     *
     * @param  ?Closure(): bool  $isRequeued  whether this job goes back to its queue if it ends now, even with its worker
     */
    public function interruptFor(object $work, ?Closure $isRequeued = null): bool
    {
        if (count($this->interrupted) >= self::MAX_DEPTH) {
            return false;
        }
        $this->interrupted[] = [$work, $this->current, $isRequeued];
        $this->current = null;

        return true;
    }

    /** Whether this job, task or command is the one in progress. */
    public function isRunning(object $work): bool
    {
        return $this->running() === $work;
    }

    /** Finishes the job, task or command in progress and goes back to the entry it interrupted. */
    public function resume(int $status): ?Entry
    {
        $this->closeFollowUps();
        $isRequeued = array_last($this->interrupted)[2] ?? null;
        if ($this->current !== null && $isRequeued !== null) {
            $this->current->requeued = $isRequeued();
        }
        try {
            return $this->finish($status);
        } finally {
            $this->current = array_pop($this->interrupted)[1] ?? null;
        }
    }

    /** The command in progress is over, but what still runs in its process belongs to it. */
    public function release(): void
    {
        array_pop($this->interrupted);
    }

    /** Forgets the current entry: another process gives its result, or nothing ran. */
    public function discard(): void
    {
        $this->current = null;
    }

    /** This job stops here, with those it started. */
    public function abort(object $work, Throwable $error): void
    {
        if (! in_array($work, array_column($this->interrupted, 0), true)) {
            // It is over: only what it deferred still ran.
            if ($this->isFollowingUp()) {
                $this->report($error);
            }

            return;
        }
        do {
            $running = $this->running();
            $this->report($error);
            $this->resume(500);
        } while ($running !== $work);
    }

    /**
     * Sends the current entry.
     *
     * @param  ?int  $durationUs  until now by default
     */
    public function finish(int $status, ?int $durationUs = null): ?Entry
    {
        $this->identifyUser();
        $entry = $this->current;
        $this->current = null;
        // A forked process inherits the entries of its parent, which will finish them itself.
        if ($entry === null || $entry->pid !== getmypid()) {
            return null;
        }
        $this->finished = $entry;
        if (! $entry->onlyFailure || $status >= 500 || $entry->hasFailed()) {
            // The entry first: if the stream is full, it says the most.
            foreach ([$entry->finish($status, $durationUs), ...$entry->earlierErrors()] as $encoded) {
                $this->transport->send($encoded->bytes, $encoded->events);
            }
        }
        $this->journal?->flush();

        return $entry;
    }

    /** What the application still does after this entry belongs to it. */
    public function follow(?Entry $entry): void
    {
        $this->callers[] = [$this->current, $this->followUp, $this->followUpsLeft];
        $this->continueWith($entry, Entry::MAX_FOLLOW_UPS);
    }

    public function isFollowingUp(): bool
    {
        return $this->current === $this->followUp;
    }

    /** The end of what followed. Only a logged error may still wait to be sent. */
    public function closeFollowUp(): void
    {
        if ($this->isFollowingUp()) {
            $this->finish(Entry::ERROR_ONLY);
            [$this->current, $this->followUp, $this->followUpsLeft] = array_pop($this->callers) ?? [null, null, 0];
        }
    }

    /** The framework may report the error of a job or task once more, when it is back in the entry that called it. */
    public function settle(Throwable $error): void
    {
        $this->settled = WeakReference::create($error);
    }

    public function announce(ScheduleAnnouncement $schedule): void
    {
        $this->transport->send($schedule->encode());
    }

    public function report(Throwable $error): void
    {
        if ($this->settled?->get() === $error || ($this->isFollowingUp() && isset($this->reported[$error]))) {
            // A job started after the response gave it before letting it through. Or it was just reported, and
            // the framework logs it.
            return;
        }
        $this->reported[$error] = true;
        $this->current?->report($error, $this->masksMessages());
        if ($this->current !== null && $this->isFollowingUp()) {
            $this->continueWith($this->finish(Entry::ERROR_ONLY), $this->processEnding ? 0 : $this->followUpsLeft - 1);
        } elseif ($this->processEnding) {
            $this->finishIfAnswered();
        }
    }

    /**
     * A line of the log, which may also be an error.
     *
     * @param  array<array-key, mixed>  $context
     * @param  ?Throwable  $error  the one that it announces, by default the one in its context
     */
    public function log(string $level, string $message, array $context, ?Throwable $error = null): void
    {
        // The error first: its own line is not one of those that precede it.
        if (in_array($level, self::ERRORS, true)) {
            $error ??= array_find($context, static fn (mixed $value): bool => $value instanceof Throwable);
            // The framework also logs each exception that is reported. Already known, it counts only once.
            $error instanceof Throwable ? $this->report($error) : $this->current?->logError($level, $message, $this->masksMessages());
        }
        // Read at once: an application can write thousands of lines.
        $settings = ($this->settings)();
        // Entirely masked, a line would say nothing.
        if ((bool) ($settings['mask_messages'] ?? false)) {
            return;
        }
        $timeUs = $this->current?->log($level, $message);
        if (filter_var($settings['logs'] ?? false, FILTER_VALIDATE_BOOL)) {
            $entry = $this->current ?? ($this->isSettled($context) ? $this->finished : null);
            $this->journal ??= new Journal($this->transport, $this->origin->root);
            $this->journal->write($entry, $level, $message, $context, $timeUs);
            if ($this->processEnding) {
                // Written by a destructor, or by another shutdown function: nothing else may come to send it.
                $this->journal->flush();
            }
        }
    }

    /** @param array<array-key, mixed> $context */
    private function isSettled(array $context): bool
    {
        $error = $this->settled?->get();

        return $error !== null && in_array($error, $context, true);
    }

    /** Called first when the process ends, see shutdown.php. */
    public static function endProcess(): void
    {
        self::$last?->processEnding();
    }

    public function processEnding(): void
    {
        // A client that is gone would stop PHP at its next output, before the end of the entry.
        ignore_user_abort(true);
        $this->processEnding = true;
        if (str_starts_with(error_get_last()['message'] ?? '', 'Uncaught ')) {
            // The uncaught error is already reported. This one is only the failure of its page.
            $this->closeFollowUp();
        }
        if ($this->current?->hasException() === true) {
            $this->finishIfAnswered();
        }
    }

    /** A fatal error or exit() ends the process without any other event. */
    public function processEnded(): void
    {
        while ($this->interrupted !== []) {
            $this->resume(500);
        }
        $this->closeFollowUps();
        $status = http_response_code();
        $this->finish(is_int($status) && $status >= 100 && $status <= 599 ? $status : $this->status);
        // Even without any entry in progress.
        $this->journal?->flush();
    }

    /**
     * Once the response has started to leave, the error page of the framework fails, and with it the normal end of
     * the process. The exception is known: there is nothing more to wait for.
     */
    private function finishIfAnswered(): void
    {
        if (headers_sent()) {
            $this->processEnded();
        }
    }

    /** The process ends, or its job is stopped, in what follows a job of a worker that the entry called. */
    private function closeFollowUps(): void
    {
        while ($this->callers !== [] && $this->isFollowingUp()) {
            $this->closeFollowUp();
        }
    }

    private function continueWith(?Entry $entry, int $left): void
    {
        $this->followUpsLeft = $left;
        $this->current = $this->followUp = $left > 0 ? $entry?->followUp() : null;
    }

    private function running(): ?object
    {
        return array_last($this->interrupted)[0] ?? null;
    }

    /** The user is known only once the application has loaded it. */
    private function identifyUser(): void
    {
        if ($this->current?->kind === EntryKind::Request && ! $this->isFollowingUp()) {
            $this->current->user = ($this->user)();
        }
    }

    private function masksMessages(): bool
    {
        return (bool) (($this->settings)()['mask_messages'] ?? false);
    }

    /** Empty, unreadable or under 1 %, this setting would become zero, and nothing would say so. */
    private function samplePercent(): int
    {
        $percent = ($this->settings)()['sample_percent'] ?? null;

        return is_numeric($percent) ? (int) ceil(clamp((float) $percent, 0, 100)) : 100;
    }
}
