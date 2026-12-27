<?php

declare(strict_types=1);

namespace Veille\Entries;

use Closure;
use Illuminate\Bus\DatabaseBatchRepository;
use Illuminate\Cache\DatabaseStore;
use Illuminate\Database\QueryException;
use Symfony\Component\Cache\Adapter\DoctrineDbalAdapter;
use Throwable;
use Veille\Masking\ErrorReport;
use Veille\Masking\MessageMasker;
use Veille\Masking\SqlMasker;
use Veille\Masking\StackFormatter;
use WeakMap;

/**
 * A request, job, command or scheduled task, with its queries and outgoing requests. The queries, hosts, lines of
 * the log and logged errors are masked at the end, when nobody waits for the application any more. An exception is
 * masked at once: kept until then, it would hold in memory all that it refers to.
 */
final class Entry
{
    private const int MAX_DETAILS = 1000;

    /** Status of an outgoing request that got no response. No server sends it. */
    public const int NO_RESPONSE = 599;

    /** Status of an error sent on its own: another entry tells how the execution ended. */
    public const int ERROR_ONLY = 100;

    /** Errors sent on their own for the same execution. A loop must not send thousands. */
    public const int MAX_FOLLOW_UPS = 10;

    /** The levels of a line of the log, sent as its status. */
    public const array LEVELS = [
        'debug' => 100, 'info' => 200, 'notice' => 250, 'warning' => 300,
        'error' => 400, 'critical' => 500, 'alert' => 550, 'emergency' => 599,
    ];

    /** Lines of the log kept in memory, then sent with an error: the last ones say the most. */
    private const int MAX_LOG_LINES = 20;

    private const int SLOW_US = 1_000_000;

    /** An older start is a clock that moved. */
    private const int MAX_BOOT_US = 60_000_000;

    /** SQL texts held until the end of the entry. */
    private const int MAX_SQL_BYTES = 1 << 20;

    /** From this many executions, a query says which line runs it. The server uses the same threshold. */
    private const int REPEATED = 5;

    private const int MAX_LOCATIONS = 16;

    /** The application is nearly always among the nearest calls. Reading further costs more, so it comes second. */
    private const int NEAR_FRAMES = 16;

    private const int MAX_FRAMES = 50;

    /** The framework repeats their queries by itself, for a rate limiter or at the end of a batch: nobody can fix it. */
    private const array INTERNALS = [DatabaseStore::class, DatabaseBatchRepository::class, DoctrineDbalAdapter::class];

    public readonly int $id;

    /** The entry to which the lines of the log belong: this one, or the one that it follows. */
    public private(set) int $logId;

    /** Process that opened this entry. */
    public readonly int $pid;

    public private(set) int $startUs;

    /** Fingerprint of the user, 0 when there is none. */
    public int $user;

    /** The task runs in the background: only its end is seen. */
    public bool $background = false;

    /** Another entry of the same trace already counts this execution. */
    public bool $counted = false;

    /** The job goes back to its queue. */
    public bool $requeued = false;

    /** A success teaches nothing and is not worth sending. */
    public bool $onlyFailure = false;

    public private(set) string $queue = '';

    public private(set) int $attempt = 0;

    /** Time spent in the queue, 0 when it is not known. */
    public private(set) int $waitedUs = 0;

    public private(set) int $queryCount = 0;

    public private(set) int $queryUs = 0;

    public private(set) int $httpCount = 0;

    public private(set) int $httpUs = 0;

    /** @var list<RecordedQuery> */
    public private(set) array $queries = [];

    /**
     * The query or the host, then the start and duration in microseconds, and the status. An array: an object
     * costs 1,100 more instructions for each query of the application.
     *
     * @var list<array{RecordedQuery|string, int, int, int}>
     */
    public private(set) array $details = [];

    private readonly int $clock;

    /** @var array<string, array<string, RecordedQuery>> by driver, then by SQL text */
    private array $known = [];

    private int $sqlBytes = 0;

    private int $locations = 0;

    /** @var list<array{string, string, int}> level and message of the last lines of the log, with their time in Unix microseconds */
    private array $log = [];

    /** @var array<string, array{ErrorReport, int, list<array{string, string, int}>}> by class and stack, each with its time and the lines that precede it */
    private array $exceptions = [];

    /** @var ?WeakMap<Throwable, array{string, string}> the key of the report that holds it, then of the one about it alone */
    private ?WeakMap $reported = null;

    /** @var ?array{Closure(): ErrorReport, list<array{string, string, int}>} with the lines that precede it */
    private ?array $loggedError = null;

    /** @param ?float $startedAt Unix seconds, now by default */
    public function __construct(
        public readonly EntryKind $kind,
        public string $label,
        public private(set) TraceContext $trace,
        public readonly Origin $origin = new Origin,
        ?float $startedAt = null,
    ) {
        $now = (int) (microtime(true) * 1e6);
        $elapsed = $startedAt === null ? 0 : $now - (int) ($startedAt * 1e6);
        $elapsed = $elapsed >= 0 && $elapsed <= self::MAX_BOOT_US ? $elapsed : 0;
        $this->startUs = $now - $elapsed;
        $this->clock = hrtime(true) - 1000 * $elapsed;
        $this->pid = (int) getmypid();
        $this->logId = $this->id = random_int(1, PHP_INT_MAX);
        $this->user = $trace->user;
        $this->attempt = $kind === EntryKind::Job ? 1 : 0;
    }

    /** @param ?float $readyAt when a worker could take this job, in Unix seconds */
    public function fromQueue(string $queue, int $attempt, ?float $readyAt = null): void
    {
        $this->queue = $queue;
        $this->attempt = clamp($attempt, 1, 0xFFFF);
        // Two machines never have exactly the same time.
        $this->waitedUs = $readyAt === null ? 0 : max(1, $this->startUs - (int) ($readyAt * 1e6));
    }

    public function elapsedUs(): int
    {
        return intdiv(hrtime(true) - $this->clock, 1000);
    }

    /**
     * Called right after the query.
     *
     * @param  ?Throwable  $error  keeps the calls that led to a failed query, which are gone from the current stack
     */
    public function query(int $durationUs, string $sql, string $driver = '', ?Throwable $error = null): void
    {
        $this->queryCount++;
        $this->queryUs += max(0, $durationUs);
        // One byte too many tells the masker that the text is truncated.
        $sql = strlen($sql) > SqlMasker::MAX_BYTES ? substr($sql, 0, SqlMasker::MAX_BYTES + 1) : $sql;
        $query = $this->known[$driver][$sql] ?? null;
        if ($query === null) {
            if ($this->sqlBytes + strlen($sql) > self::MAX_SQL_BYTES) {
                return;
            }
            $this->sqlBytes += strlen($sql);
            $this->queries[] = $this->known[$driver][$sql] = $query = new RecordedQuery($sql, $driver);
        }
        if (++$query->count === self::REPEATED && $this->locations < self::MAX_LOCATIONS) {
            $this->locations++;
            $this->locate($query, $error);
        }
        $this->addDetail($query, $durationUs, $error === null ? 200 : 500);
    }

    /** Called when the response of an outgoing request arrives, or when it will not. */
    public function httpRequest(int $durationUs, string $host, int $status): void
    {
        $this->httpCount++;
        $this->httpUs += $durationUs;
        $this->addDetail($host, $durationUs, $status);
    }

    /**
     * Several exceptions may be reported. The last one belongs to this entry, and the others to earlierErrors().
     * One that comes again, or inside another one, is the same error: Laravel logs what it reports, then the
     * response brings it back. In a loop, those with the same stack are too: the server gathers them in one issue.
     */
    public function report(Throwable $error, bool $maskMessage = false): void
    {
        $reported = $this->reported ??= new WeakMap;
        $key = $reported[$error][0] ?? '';
        $report = $this->exceptions[$key] ?? null;
        if ($report === null) {
            $report = [ErrorReport::fromException($error, $this->origin->root, $maskMessage), $this->startUs + $this->elapsedUs(), $this->log];
            $key = $report[0]->class.' '.$report[0]->stack;
            for ($cause = $error; $cause !== null; $cause = $cause->getPrevious()) {
                if ($cause instanceof QueryException && ! isset($reported[$cause])) {
                    // Laravel announces only the queries that succeed.
                    $driver = $cause->getConnectionDetails()['driver'] ?? null;
                    $this->query(0, $cause->getSql(), is_string($driver) ? $driver : '', $cause);
                }
                unset($this->exceptions[$reported[$cause][1] ?? '']);
                $reported[$cause] = [$key, $cause === $error ? $key : ''];
            }
        }
        unset($this->exceptions[$key]);
        $this->exceptions = [...array_slice($this->exceptions, 0, self::MAX_FOLLOW_UPS), $key => $report];
    }

    /**
     * An error logged without an exception. Only the first is kept, so that a loop costs nothing, and an
     * exception replaces it: it is often the same error, with its real origin.
     */
    public function logError(string $level, string $message, bool $maskMessage = false): void
    {
        if ($this->hasFailed()) {
            return;
        }
        $message = substr($message, 0, MessageMasker::MAX_BYTES + 1);
        $frames = debug_backtrace(DEBUG_BACKTRACE_IGNORE_ARGS);
        $root = $this->origin->root;
        $report = static fn (): ErrorReport => ErrorReport::fromLog($level, $message, $frames, $root, $maskMessage);
        $this->loggedError = [$report, $this->log];
    }

    /**
     * Any line of the log, once its own error is known: it does not precede itself.
     *
     * @return int its time, in Unix microseconds
     */
    public function log(string $level, string $message): int
    {
        if (count($this->log) === self::MAX_LOG_LINES) {
            array_shift($this->log);
        }
        $timeUs = (int) (microtime(true) * 1e6);
        // One byte too many tells the masker that the text is truncated.
        $this->log[] = [$level, substr($message, 0, MessageMasker::MAX_BYTES + 1), $timeUs];

        return $timeUs;
    }

    public function hasException(): bool
    {
        return $this->exceptions !== [];
    }

    /** An exception was reported, or an error logged. */
    public function hasFailed(): bool
    {
        return $this->hasException() || $this->loggedError !== null;
    }

    public function error(): ?ErrorReport
    {
        return array_last($this->exceptions)[0] ?? ($this->loggedError === null ? null : $this->loggedError[0]());
    }

    /** What the jobs and commands started by this entry must know. */
    public function context(): TraceContext
    {
        return new TraceContext($this->trace->id, $this->trace->samplePercent, $this->trace->kept, $this->user);
    }

    public function finish(int $status, ?int $durationUs = null): EncodedEntry
    {
        $durationUs ??= $this->elapsedUs();
        $error = $this->error();
        if ($error !== null || $status >= 500 || $durationUs > self::SLOW_US) {
            $this->trace = new TraceContext($this->trace->id, 100, true);
        }

        $log = array_last($this->exceptions)[2] ?? $this->loggedError[1] ?? ($status >= 500 ? $this->log : []);

        return new EntryEncoder($this)->encode($status, $durationUs, $error, $log);
    }

    /**
     * The exceptions reported before the last one, once this entry is finished.
     *
     * @return list<EncodedEntry>
     */
    public function earlierErrors(): array
    {
        $encoded = [];
        foreach (array_slice($this->exceptions, 0, -1) as $report) {
            $entry = $this->followUp();
            $entry->exceptions = ['' => $report];
            $entry->startUs = $report[1];
            $encoded[] = $entry->finish(self::ERROR_ONLY, 0);
        }

        return $encoded;
    }

    /** What still runs once this entry is finished: same trace, same name, already counted. */
    public function followUp(): self
    {
        $next = new self($this->kind, $this->label, $this->context(), $this->origin);
        $next->counted = true;
        $next->onlyFailure = true;
        $next->queue = $this->queue;
        $next->attempt = $this->attempt;
        $next->log = $this->log;
        $next->logId = $this->logId;

        return $next;
    }

    private function locate(RecordedQuery $query, ?Throwable $error): void
    {
        $stack = new StackFormatter($this->origin->root);
        $frames = $error?->getTrace() ?? debug_backtrace(DEBUG_BACKTRACE_IGNORE_ARGS, self::NEAR_FRAMES);
        $location = $stack->callSite($frames);
        // The nearest calls are enough to know those of Laravel.
        $internal = array_any($frames, static fn (array $frame): bool => in_array($frame['class'] ?? '', self::INTERNALS, true));
        if ($location === null && $error === null) {
            $location = $stack->callSite(debug_backtrace(DEBUG_BACKTRACE_IGNORE_ARGS, self::MAX_FRAMES));
        }
        $query->location = $location ?? '';
        $query->internal = $internal && $query->location === '';
    }

    private function addDetail(RecordedQuery|string $subject, int $durationUs, int $status): void
    {
        if (count($this->details) < self::MAX_DETAILS) {
            $startUs = max(1, $this->startUs + $this->elapsedUs() - max(0, $durationUs));
            $this->details[] = [$subject, $startUs, $durationUs, $status];
        }
    }
}
