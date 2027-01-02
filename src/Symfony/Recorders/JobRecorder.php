<?php

declare(strict_types=1);

namespace Veille\Symfony\Recorders;

use Override;
use ReflectionProperty;
use Symfony\Component\EventDispatcher\EventSubscriberInterface;
use Symfony\Component\Messenger\Bridge\AmazonSqs\Transport\AmazonSqsTransport;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\Event\AbstractWorkerMessageEvent;
use Symfony\Component\Messenger\Event\SendMessageToTransportsEvent;
use Symfony\Component\Messenger\Event\WorkerMessageFailedEvent;
use Symfony\Component\Messenger\Event\WorkerMessageHandledEvent;
use Symfony\Component\Messenger\Event\WorkerMessageReceivedEvent;
use Symfony\Component\Messenger\Event\WorkerRunningEvent;
use Symfony\Component\Messenger\Exception\WrappedExceptionsInterface;
use Symfony\Component\Messenger\Stamp\DelayStamp;
use Symfony\Component\Messenger\Stamp\RedeliveryStamp;
use Symfony\Component\Messenger\Stamp\SerializerStamp;
use Veille\Entries\EntryKind;
use Veille\Entries\TraceContext;
use Veille\Masking\MessageMasker;
use Veille\Recorders\EntryTracker;
use Veille\Symfony\MessageName;

/**
 * Each attempt of a message that a worker receives, in the trace of the entry that sent it. Those of the scheduler are
 * scheduled tasks.
 */
final class JobRecorder implements EventSubscriberInterface
{
    private const int FIRST = 4096;

    private const int LAST = -4096;

    /**
     * In the context that Symfony keeps with the message for its serializer. A stamp of Veille would stop an application
     * that reads the same queue without this package.
     */
    private const string CONTEXT = 'veille';

    private const string QUEUED_AT = 'queuedAt';

    /** The one that the worker has given last. */
    private ?object $received = null;

    /** @param bool $sqsComparesContent whether two identical messages must count as one for Amazon SQS, as Symfony asks before its version 8.2 */
    public function __construct(
        private readonly SafeTracker $tracker,
        private readonly ScheduleRecorder $tasks,
        private readonly bool $sqsComparesContent,
    ) {}

    #[Override]
    public static function getSubscribedEvents(): array
    {
        return [
            SendMessageToTransportsEvent::class => ['sending', self::LAST],
            WorkerMessageReceivedEvent::class => ['received', self::FIRST],
            WorkerMessageHandledEvent::class => ['handled', self::LAST],
            // Symfony decides between both whether to try again.
            WorkerMessageFailedEvent::class => [['threw', self::FIRST], ['failed', self::LAST]],
            WorkerRunningEvent::class => ['ready', self::FIRST],
        ];
    }

    public function sending(SendMessageToTransportsEvent $event): void
    {
        $this->tracker->record(function (EntryTracker $tracker) use ($event): void {
            if ($this->sqsComparesContent && array_any($event->getSenders(), self::isFifo(...))) {
                // With what Veille adds, no two messages would have the same content.
                return;
            }
            $envelope = $event->getEnvelope();
            $event->setEnvelope($envelope->withoutAll(SerializerStamp::class)->with(new SerializerStamp([
                ...$envelope->last(SerializerStamp::class)?->getContext() ?? [],
                self::CONTEXT => [self::QUEUED_AT => microtime(true), ...$tracker->context()?->toArray() ?? []],
            ])));
        });
    }

    public function received(WorkerMessageReceivedEvent $event): void
    {
        $this->tracker->record(function (EntryTracker $tracker) use ($event): void {
            $this->begin($tracker, $event);
            $this->received = $event->getEnvelope()->getMessage();
        });
    }

    public function handled(WorkerMessageHandledEvent $event): void
    {
        $this->tracker->record(function (EntryTracker $tracker) use ($event): void {
            $this->begin($tracker, $event);
            self::finish($tracker, 200);
        });
    }

    public function threw(WorkerMessageFailedEvent $event): void
    {
        $this->tracker->record(function (EntryTracker $tracker) use ($event): void {
            $this->begin($tracker, $event);
            $error = $event->getThrowable();
            // Symfony gathers those of all the handlers.
            foreach ($error instanceof WrappedExceptionsInterface ? $error->getWrappedExceptions(recursive: true) : [$error] as $cause) {
                $tracker->report($cause);
            }
        });
    }

    public function failed(WorkerMessageFailedEvent $event): void
    {
        $this->tracker->record(static fn (EntryTracker $tracker) => self::finish($tracker, 500, $event->willRetry()));
    }

    /** The worker is ready for another message. */
    public function ready(): void
    {
        $this->tracker->record(function (EntryTracker $tracker): void {
            $tracker->closeFollowUp();
            if ($this->received !== null && $tracker->isRunning($this->received)) {
                // The application refused it, or its handler waits for others to treat them together.
                $tracker->discard();
                $tracker->resume(200);
            }
            $this->received = null;
        });
    }

    /** Does nothing for the message in progress. The others were waiting to be treated together: only their end is known. */
    private function begin(EntryTracker $tracker, AbstractWorkerMessageEvent $event): void
    {
        $envelope = $event->getEnvelope();
        $message = $envelope->getMessage();
        // What followed another message of the same batch is over.
        $tracker->closeFollowUp();
        if ($tracker->isRunning($message)) {
            return;
        }
        $isTask = ScheduleRecorder::isTask($event);
        if (! $tracker->interruptFor($message)) {
            return;
        }
        $context = $envelope->last(SerializerStamp::class)?->getContext()[self::CONTEXT] ?? null;
        $entry = $tracker->begin($isTask ? EntryKind::Task : EntryKind::Job, $isTask ? $this->tasks->name($envelope) : MessageName::of($message), TraceContext::fromArray($context));
        if (! $isTask) {
            $attempt = RedeliveryStamp::getRetryCountFromEnvelope($envelope) + 1;
            $entry->fromQueue(MessageMasker::queue($event->getReceiverName()), $attempt, self::readyAt($envelope, $context));
            // Neither done nor failed, it goes back to its queue, even if its worker dies.
            $entry->requeued = true;
        }
    }

    private static function finish(EntryTracker $tracker, int $status, bool $requeued = false): void
    {
        if ($tracker->current !== null) {
            $tracker->current->requeued = $requeued;
        }
        $tracker->follow($tracker->resume($status));
    }

    /** Whether it leads to a queue of Amazon SQS that refuses a second identical message. The name of these queues always ends so. */
    private static function isFifo(object $sender): bool
    {
        if (! $sender instanceof AmazonSqsTransport) {
            return false;
        }
        $connection = new ReflectionProperty(AmazonSqsTransport::class, 'connection')->getValue($sender);
        $configuration = is_object($connection) ? new ReflectionProperty($connection, 'configuration')->getValue($connection) : null;
        $queue = is_array($configuration) ? $configuration['queue_name'] ?? null : null;

        return ! is_string($queue) || str_ends_with($queue, '.fifo');
    }

    /** Since when a worker could take this message, in Unix seconds. */
    private static function readyAt(Envelope $envelope, mixed $context): ?float
    {
        // For another try, or from the queue of those that failed, it is not known.
        $queuedAt = is_array($context) && $envelope->last(RedeliveryStamp::class) === null ? $context[self::QUEUED_AT] ?? null : null;

        return is_float($queuedAt) ? $queuedAt + ($envelope->last(DelayStamp::class)?->getDelay() ?? 0) / 1000 : null;
    }
}
