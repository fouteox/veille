<?php

declare(strict_types=1);

use Symfony\Component\Cache\Adapter\ArrayAdapter;
use Symfony\Component\Clock\Clock;
use Symfony\Component\Clock\MockClock;
use Symfony\Component\Clock\NativeClock;
use Symfony\Component\Console\Messenger\RunCommandMessage;
use Symfony\Component\EventDispatcher\EventDispatcher;
use Symfony\Component\Messenger\Bridge\AmazonSqs\Transport\AmazonSqsTransportFactory;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\Event\SendMessageToTransportsEvent;
use Symfony\Component\Messenger\Event\WorkerMessageFailedEvent;
use Symfony\Component\Messenger\Event\WorkerMessageHandledEvent;
use Symfony\Component\Messenger\Event\WorkerMessageReceivedEvent;
use Symfony\Component\Messenger\Event\WorkerRunningEvent;
use Symfony\Component\Messenger\Event\WorkerStartedEvent;
use Symfony\Component\Messenger\Exception\HandlerFailedException;
use Symfony\Component\Messenger\Exception\UnrecoverableMessageHandlingException;
use Symfony\Component\Messenger\Message\RedispatchMessage;
use Symfony\Component\Messenger\Stamp\DelayStamp;
use Symfony\Component\Messenger\Stamp\RedeliveryStamp;
use Symfony\Component\Messenger\Stamp\SerializerStamp;
use Symfony\Component\Messenger\Stamp\TransportNamesStamp;
use Symfony\Component\Messenger\Transport\InMemory\InMemoryTransport;
use Symfony\Component\Messenger\Transport\Serialization\PhpSerializer;
use Symfony\Component\Messenger\Worker;
use Symfony\Component\Scheduler\Event\FailureEvent;
use Symfony\Component\Scheduler\Event\PostRunEvent;
use Symfony\Component\Scheduler\Event\PreRunEvent;
use Symfony\Component\Scheduler\Generator\MessageContext;
use Symfony\Component\Scheduler\Messenger\ScheduledStamp;
use Symfony\Component\Scheduler\Messenger\ServiceCallMessage;
use Symfony\Component\Scheduler\RecurringMessage;
use Symfony\Component\Scheduler\Schedule;
use Symfony\Component\Scheduler\ScheduleProviderInterface;
use Symfony\Component\Scheduler\Trigger\CallbackMessageProvider;
use Symfony\Component\Scheduler\Trigger\CallbackTrigger;
use Symfony\Component\Scheduler\Trigger\ExcludeTimeTrigger;
use Veille\Entries\Entry;
use Veille\Entries\EntryKind;
use Veille\Entries\Flag;
use Veille\Recorders\EntryTracker;
use Veille\Symfony\MessageName;
use Veille\Symfony\Recorders\JobRecorder;
use Veille\Symfony\Recorders\ScheduleRecorder;
use Veille\Tests\Support\Frame;
use Veille\Tests\Support\Invoice;
use Veille\Tests\Support\Receipt;
use Veille\Tests\Support\SymfonyApplication;
use Veille\Tests\Support\SymfonySchedule;

beforeEach(function () {
    // A worker, until it has nothing left to do.
    $this->work = fn (): array => $this->command('messenger:consume async --stop-when-empty --sleep=0');
    $this->send = function (object ...$messages): void {
        foreach ($messages as $message) {
            $this->application()->bus->dispatch($message);
        }
    };
});

it('sends a message and its queries, in the trace of the request that sent it', function () {
    $this->application()->work = fn () => ($this->send)(new Invoice(CANARY));
    $this->visit('/orders/42');
    $this->application()->work = static fn (SymfonyApplication $app) => $app->database->fetchOne('select 1');

    ($this->work)();

    [$request, $job] = $this->frames()->entries();
    expect($job->get('kind', 'label', 'status', 'query_count', 'queue', 'attempt'))
        ->toBe([EntryKind::Job->value, Invoice::class, 200, 1, 'async', 1])
        ->and($job->id('trace_id'))->toBe($request->id('trace_id'))
        ->and($job->int('waited_us'))->toBeBetween(1, 10_000_000)
        ->and($job->has(Flag::REQUEUED))->toBeFalse()
        ->and($this->veille->bytes())->not->toContain(CANARY);
});

it('sends each attempt of a message that fails, with the exception of its handler', function () {
    $this->application()->bus->dispatch(new Invoice('Ada'));
    $this->application()->work = static fn () => throw new LogicException('No stock');

    ($this->work)();

    $jobs = $this->frames()->entries();
    expect($jobs->rows('status', 'attempt', 'exception_class', 'message'))
        ->toBe([[500, 1, 'LogicException', 'No stock'], [500, 2, 'LogicException', 'No stock']])
        ->and($jobs[0]->has(Flag::REQUEUED))->toBeTrue()
        ->and($jobs[1]->has(Flag::REQUEUED))->toBeFalse()
        // When it came back to its queue is not known.
        ->and($jobs[1]->int('waited_us'))->toBe(0);
});

it('tells the message that will not be tried again', function () {
    $this->application()->bus->dispatch(new Invoice('Ada'));
    $this->application()->work = static fn () => throw new UnrecoverableMessageHandlingException('Unknown customer');

    ($this->work)();

    expect($this->frames()->entries()->sole()->has(Flag::REQUEUED))->toBeFalse();
});

it('does not count the delay that the application asked for as a wait', function () {
    $this->application()->bus->dispatch(new Invoice('Ada'), [new DelayStamp(60_000), new SerializerStamp(['groups' => ['mail']])]);
    $this->service(MockClock::class, 'clock')->sleep(61);

    ($this->work)();

    expect($this->frames()->entries()->sole()->int('waited_us'))->toBe(1);
});

it('leaves to Amazon SQS the messages that it compares', function (bool $comparesContent, string $queue, bool $isLeft) {
    $transport = new AmazonSqsTransportFactory()->createTransport("sqs://default/$queue", [], new PhpSerializer);
    $envelope = new Envelope(new Invoice('Ada'));
    $event = new SendMessageToTransportsEvent($envelope, ['memory' => new InMemoryTransport, 'orders' => $transport]);

    new JobRecorder($this->tracker(), new ScheduleRecorder($this->tracker(), [], null, new EventDispatcher), $comparesContent)->sending($event);

    expect($event->getEnvelope() === $envelope)->toBe($isLeft);
})->with([[true, 'orders.fifo', true], [true, 'orders', false], [false, 'orders.fifo', false]]);

it('leaves in a request a message that it treats itself', function () {
    $this->application()->work = function (SymfonyApplication $app): void {
        $app->work = null;
        ($this->send)(new Envelope(new Invoice('Ada'), [new TransportNamesStamp([])]));
    };

    $this->visit('/orders/42');

    expect($this->frames()->entries()->rows('label'))->toBe([['GET /orders/{id}']]);
});

it('leaves a message that the application refuses', function () {
    $this->application()->bus->dispatch(new Invoice('Ada'));
    $this->application()->bus->dispatch(new Receipt);
    $this->listen(WorkerMessageReceivedEvent::class, static fn (WorkerMessageReceivedEvent $event) => $event->shouldHandle(! $event->getEnvelope()->getMessage() instanceof Invoice));

    ($this->work)();

    expect($this->frames()->entries()->rows('label', 'status'))->toBe([[Receipt::class, 200]]);
});

it('counts once each message of a handler that treats several together', function () {
    foreach ([true, false, true, true] as $isPrintable) {
        $this->application()->bus->dispatch(new Receipt($isPrintable));
    }

    ($this->work)();

    $jobs = $this->frames()->entries()->rows('status', 'exception_class', 'attempt');
    sort($jobs);
    // One of them is tried again, and fails again.
    expect($jobs)->toBe([[200, '', 1], [200, '', 1], [200, '', 1], [500, 'LogicException', 1], [500, 'LogicException', 2]]);
});

it('gives its own error and its own end to the message that makes a handler treat several together', function (bool $isPrintable, array $last) {
    foreach ([true, true, $isPrintable] as $printable) {
        $this->application()->bus->dispatch(new Receipt($printable));
    }

    ($this->work)();

    $jobs = $this->frames()->entries()->map(static fn (Frame $job): array => [...$job->get('status', 'exception_class'), $job->has(Flag::REQUEUED)]);
    expect($jobs->sort()->values()->all())->toBe([[200, '', false], [200, '', false], ...$last]);
})->with([
    [true, [[200, '', false]]],
    'then tried again' => [false, [[500, 'LogicException', false], [500, 'LogicException', true]]],
]);

it('counts in a message the command that it runs, and names it', function () {
    $this->application()->bus->dispatch(new RunCommandMessage('app:import '.CANARY), [new TransportNamesStamp(['async'])]);
    $this->application()->work = static function (SymfonyApplication $app): void {
        $app->database->fetchOne('select 1');
    };

    ($this->work)();

    expect($this->frames()->entries()->rows('label', 'status', 'query_count', 'message'))->toBe([['console app:import', 200, 1, '']])
        ->and($this->veille->bytes())->not->toContain(CANARY);
});

it('sends what stops a worker between two messages', function () {
    $this->listen(WorkerStartedEvent::class, static fn () => throw new LogicException('Queue is gone'));

    ($this->work)();

    expect($this->frames()->entries()->rows('kind', 'label', 'status', 'exception_class'))
        ->toBe([[EntryKind::Command->value, 'console messenger:consume', 500, 'LogicException']]);
});

it('sends an error that is logged after a message, apart', function () {
    $this->application()->bus->dispatch(new Invoice('Ada'));
    $this->listen(WorkerRunningEvent::class, fn () => null);
    $this->listen(WorkerMessageHandledEvent::class, fn () => $this->application()->logger->error('Late'), -8192);

    ($this->work)();

    expect($this->frames()->entries()->rows('status', 'message'))->toBe([[200, ''], [Entry::ERROR_ONLY, 'Late']]);
});

it('does not count as a wait the time in the queue of the messages that failed', function () {
    $this->application()->bus->dispatch(new Invoice('Ada'), [new DelayStamp(50), new SerializerStamp(['groups' => ['mail']])]);
    $this->service(MockClock::class, 'clock')->sleep(1);
    usleep(300_000);
    $this->application()->work = static fn () => throw new UnrecoverableMessageHandlingException('Unknown customer');
    ($this->work)();
    $this->application()->work = null;
    $this->listen(WorkerMessageReceivedEvent::class, static fn (WorkerMessageReceivedEvent $event) => expect($event->getEnvelope()->last(SerializerStamp::class)?->getContext())->toHaveKey('groups'));

    $this->command('messenger:consume failed --stop-when-empty --sleep=0');

    [$first, $again] = $this->frames()->entries();
    expect($first->int('waited_us'))->toBeGreaterThan(250_000)
        ->and($again->get('queue', 'status'))->toBe(['failed', 200])
        ->and($again->int('waited_us'))->toBe(0);
});

it('counts in a message what the application does around it', function (string $event, int $status) {
    $this->application()->bus->dispatch(new Invoice('Ada'), [new RedeliveryStamp(1)]);
    $this->application()->work = static fn () => $status === 500 ? throw new LogicException : null;
    foreach ([2048, -2048] as $priority) {
        $this->listen($event, fn () => $this->application()->database->fetchOne('select 1'), $priority);
    }

    ($this->work)();

    expect($this->frames()->entries()->rows('status', 'query_count'))->toBe([[$status, 2]]);
})->with([[WorkerMessageReceivedEvent::class, 200], [WorkerMessageHandledEvent::class, 200], [WorkerMessageFailedEvent::class, 500]]);

it('keeps the context that the application gives while it sends', function () {
    $this->listen(SendMessageToTransportsEvent::class, static fn (SendMessageToTransportsEvent $event) => $event->setEnvelope($event->getEnvelope()->with(new SerializerStamp(['groups' => ['mail']]))));
    $this->application()->bus->dispatch(new Invoice('Ada'));

    ($this->work)();

    expect($this->frames()->entries()->sole()->int('waited_us'))->toBeGreaterThan(0);
});

it('sends the cause of a message that fails inside another one', function () {
    $this->application()->bus->dispatch(new Invoice('Ada'), [new RedeliveryStamp(1)]);
    $this->application()->work = static function (SymfonyApplication $app, ?Invoice $invoice = null): void {
        if ($invoice?->customer === 'Bob') {
            throw new LogicException('No stock');
        }
        $app->bus->dispatch(new Envelope(new Invoice('Bob'), [new TransportNamesStamp([])]));
    };

    ($this->work)();

    expect($this->frames()->entries()->rows('exception_class', 'message'))->toBe([['LogicException', 'No stock']]);
});

it('takes for an error the message that fails in a request, when the application logs it', function () {
    $this->application()->work = static function (SymfonyApplication $app): void {
        $app->work = static fn () => throw new LogicException('No stock');
        try {
            $app->bus->dispatch(new Envelope(new Invoice('Ada'), [new TransportNamesStamp([])]));
        } catch (HandlerFailedException $error) {
            $app->logger->error('Not sent', ['exception' => $error]);
        }
    };

    $this->visit('/orders/42');

    expect($this->frames()->entries()->rows('status', 'exception_class'))->toBe([[200, HandlerFailedException::class]]);
});

it('sends a message whose worker stops before its end, which goes back to its queue', function () {
    $this->application()->bus->dispatch(new Invoice('Ada'));
    // As in the shutdown of the process.
    $this->application()->work = fn () => $this->tracker()->record(static fn (EntryTracker $tracker) => $tracker->processEnded());

    ($this->work)();

    expect($this->frames()->entries()[0]->has(Flag::REQUEUED))->toBeTrue();
});

it('sends in its message the error that stops a worker', function () {
    $this->application()->bus->dispatch(new Invoice('Ada'));
    $this->listen(WorkerMessageHandledEvent::class, static fn () => throw new LogicException('Queue is gone'));

    ($this->work)();
    $this->tracker()->record(static fn (EntryTracker $tracker) => $tracker->processEnded());

    expect($this->frames()->entries()->rows('label', 'status', 'message'))->toBe([[Invoice::class, 500, 'Queue is gone']]);
});

it('names a message without its values', function (object $message, string $name) {
    expect(MessageName::of($message))->toBe($name);
})->with([
    [new Envelope(new Receipt), Receipt::class],
    [new RedispatchMessage(new Envelope(new Receipt)), Receipt::class],
    [new ServiceCallMessage('App\CleanUp', arguments: [CANARY]), 'App\CleanUp'],
    [new ServiceCallMessage('App\CleanUp', 'files'), 'App\CleanUp::files'],
    [new RunCommandMessage(' app:import '.CANARY), 'console app:import'],
    [new RunCommandMessage('app:import"'.CANARY.'"'), 'console command'],
    [new RunCommandMessage('-p'.CANARY.' app:import'), 'console command'],
]);

describe('scheduler', function () {
    beforeEach(function () {
        $this->schedule = $this->service(SymfonySchedule::class);
        $this->clock = $this->service(MockClock::class, 'clock');
        // The worker reads this one, and waits without waiting.
        Clock::set($this->clock);
        $this->run = function (string $until): void {
            $this->command('messenger:consume scheduler_default --time-limit='.(new DateTimeImmutable($until, new DateTimeZone('UTC'))->getTimestamp() - $this->clock->now()->getTimestamp()));
        };
    });

    afterEach(fn () => Clock::set(new NativeClock));

    it('sends a scheduled task, and tells when each one must run next', function () {
        $this->schedule->add(
            RecurringMessage::cron('0 3 * * *', new Invoice('Ada')),
            RecurringMessage::cron('30 4 * * *', new RunCommandMessage('app:import '.CANARY)),
            RecurringMessage::cron('0 5 * * *', new Receipt)->withJitter(30),
            RecurringMessage::every('1 hour', new Receipt),
        );

        ($this->run)('2027-03-10 03:00:30');

        $frames = $this->frames();
        $schedules = $frames->filter(static fn ($frame) => $frame->isSchedule())->values();
        expect($schedules->map(static fn ($frame) => array_map(static fn (int $date): string => gmdate('j H:i', $date), $frame->tasks()))->all())->toBe([
            [Invoice::class => '10 03:00', 'console app:import' => '10 04:30'],
            [Invoice::class => '11 03:00', 'console app:import' => '10 04:30'],
        ])
            ->and($frames->entries()->rows('kind', 'label', 'status', 'queue'))->toBe([[EntryKind::Task->value, Invoice::class, 200, '']])
            ->and($this->veille->bytes())->not->toContain(CANARY);
    });

    it('adds their schedule to the tasks that have the same name', function () {
        $once = new DateTimeImmutable('2027-03-10 03:30:00', new DateTimeZone('UTC'));
        $this->schedule->add(
            RecurringMessage::cron('0 3 * * *', new Invoice('Ada')),
            RecurringMessage::cron('0 5 10 * *', new Invoice('Ada'))->withJitter(30),
            RecurringMessage::cron('0 3 * * *', new Receipt),
            RecurringMessage::every('2 hours', new Receipt),
            RecurringMessage::trigger(new CallbackTrigger(static fn (DateTimeImmutable $now): ?DateTimeImmutable => $now < $once ? $once : null), new Receipt),
            RecurringMessage::cron('0 4 * * *', new RunCommandMessage('app:import '.CANARY)),
        );

        ($this->run)('2027-03-10 05:30:00');

        $frames = $this->frames();
        expect(array_keys($frames->firstOrFail(static fn ($frame) => $frame->isSchedule())->tasks()))->toBe([Invoice::class.' (0 3 * * *)', Receipt::class.' (0 3 * * *)', 'console app:import'])
            ->and($frames->entries()->rows('label'))->toEqualCanonicalizing([
                [Invoice::class.' (0 3 * * *)'],
                [Receipt::class.' (0 3 * * *)'],
                ['console app:import'],
                [Receipt::class.' (every 2 hours)'],
                [Invoice::class.' (0 5 10 * *)'],
                // What this trigger says of itself changes with each worker.
                [Receipt::class],
            ]);
    });

    it('gives a late task the date when it had to run', function () {
        $this->schedule->add(RecurringMessage::cron('0 3 * * *', new Invoice('Ada')), RecurringMessage::cron('5 3 * * *', new Receipt));
        // The first one takes twenty minutes.
        $this->application()->work = fn () => $this->clock->sleep(1200);

        ($this->run)('2027-03-10 03:21:00');

        $starts = $this->frames()->filter(static fn ($frame) => $frame->isSchedule())->map(static fn ($frame) => gmdate('H:i', intdiv($frame->int('start_us'), 1_000_000)));
        expect($starts->values()->all())->toBe(['02:59', '03:00', '03:05']);
    });

    it('tells once in a minute the tasks whose date is known', function () {
        $at = static fn (string $time): RecurringMessage => RecurringMessage::cron($time, new Receipt);
        $excluded = new ExcludeTimeTrigger($at('0 6 * * *')->getTrigger(), new DateTimeImmutable('2020-01-01'), new DateTimeImmutable('2020-01-02'));
        $this->schedule->add(
            RecurringMessage::cron('0 3 * * *', new Invoice('Ada')),
            $at('0 3 * * *'),
            RecurringMessage::trigger($excluded, new RunCommandMessage('app:excluded')),
            RecurringMessage::trigger(new ExcludeTimeTrigger(RecurringMessage::every('1 hour', new Receipt)->getTrigger(), new DateTimeImmutable('2020-01-01'), new DateTimeImmutable('2020-01-02')), new RunCommandMessage('app:period')),
            RecurringMessage::cron('0 7 * * *', new CallbackMessageProvider(static fn () => throw new LogicException, 'id')),
        );

        ($this->run)('2027-03-10 03:00:30');

        $schedules = $this->frames()->filter(static fn ($frame) => $frame->isSchedule())->values();
        expect($schedules->map(static fn ($frame) => array_keys($frame->tasks()))->all())->toBe(array_fill(0, 2, [Invoice::class, Receipt::class, 'console app:excluded']));
    });

    it('tells nothing of the tasks when a worker only has messages: another one may run them', function () {
        $this->schedule->add(RecurringMessage::cron('0 3 * * *', new Invoice('Ada')));
        $this->application()->bus->dispatch(new Receipt);

        ($this->work)();

        expect($this->frames())->toHaveCount(1);
    });

    it('waits for the first task of a schedule that remembers the last one', function () {
        $this->schedule->getSchedule()->stateful(new ArrayAdapter);
        $this->schedule->add(RecurringMessage::cron('0 3 * * *', new Invoice('Ada')));

        ($this->run)('2027-03-10 03:00:30');

        expect(gmdate('H:i', intdiv($this->frames()->schedule()->int('start_us'), 1_000_000)))->toBe('03:00');
    });

    it('takes for a message the one that the scheduler sends to a queue', function () {
        $this->schedule->add(RecurringMessage::cron('0 3 * * *', new RedispatchMessage(new Invoice('Ada'), 'async')));
        ($this->run)('2027-03-10 03:00:30');
        $before = $this->frames()->count();

        ($this->work)();

        $frames = $this->frames();
        expect($frames->entries()->rows('kind', 'label'))->toBe([[EntryKind::Task->value, Invoice::class], [EntryKind::Job->value, Invoice::class]])
            ->and($frames->count())->toBe($before + 1);
    });

    it('reads each schedule once, and those that it can', function () {
        $good = new class implements ScheduleProviderInterface
        {
            public static int $reads = 0;

            public function getSchedule(): Schedule
            {
                self::$reads++;

                return new Schedule()->with(RecurringMessage::cron('0 3 * * *', new Receipt));
            }
        };
        $bad = new class implements ScheduleProviderInterface
        {
            public function getSchedule(): never
            {
                throw new LogicException('No database');
            }
        };
        $recorder = new ScheduleRecorder($this->tracker(), ['bad' => $bad, 'good' => $good], null, new EventDispatcher);
        $recorder->started(new WorkerStartedEvent(new Worker(['scheduler_good' => new InMemoryTransport], $this->application()->bus)));

        foreach (['03:00', '03:01'] as $time) {
            $context = new MessageContext('good', 'id', RecurringMessage::every('1 minute', new Receipt)->getTrigger(), new DateTimeImmutable("2027-03-10 $time"));
            $recorder->received(new WorkerMessageReceivedEvent(new Envelope(new Receipt, [new ScheduledStamp($context)]), 'scheduler_good'));
        }

        expect($this->frames()->map(static fn (Frame $frame): array => array_keys($frame->tasks()))->all())->toBe([[Receipt::class], [Receipt::class], [Receipt::class]])
            ->and($good::$reads)->toBe(1);
    });

    it('follows a schedule that the application changes while its worker runs', function () {
        $provider = new class implements ScheduleProviderInterface
        {
            private ?Schedule $schedule = null;

            public function getSchedule(): Schedule
            {
                return $this->schedule ??= new Schedule()->add(RecurringMessage::cron('0 3 * * *', new Invoice('Ada')));
            }
        };
        $recorder = new ScheduleRecorder($this->tracker(), ['reports' => $provider], null, new EventDispatcher);
        $recorder->started(new WorkerStartedEvent(new Worker(['scheduler_reports' => new InMemoryTransport], $this->application()->bus)));

        $provider->getSchedule()->clear()->add($task = RecurringMessage::cron('5 3 * * *', new Receipt));
        $context = new MessageContext('reports', $task->getId(), $task->getTrigger(), new DateTimeImmutable('2027-03-10 03:05'));
        $recorder->received(new WorkerMessageReceivedEvent(new Envelope(new Receipt, [new ScheduledStamp($context)]), 'scheduler_reports'));

        expect($this->frames()->map(static fn (Frame $frame): array => array_keys($frame->tasks()))->all())->toBe([[Invoice::class], [Receipt::class]]);
    });

    it('leaves the listeners of a schedule that another service keeps', function () {
        $dispatcher = new EventDispatcher;
        $inner = new class($dispatcher) implements ScheduleProviderInterface
        {
            private ?Schedule $schedule = null;

            public function __construct(private readonly EventDispatcher $dispatcher) {}

            public function getSchedule(): Schedule
            {
                if ($this->schedule === null) {
                    $this->schedule = new Schedule;
                    $this->dispatcher->addListener(PreRunEvent::class, static fn () => null);
                }

                return $this->schedule;
            }
        };
        $provider = new class($inner) implements ScheduleProviderInterface
        {
            public function __construct(private readonly ScheduleProviderInterface $inner) {}

            public function getSchedule(): Schedule
            {
                return $this->inner->getSchedule();
            }
        };
        $worker = new Worker(['scheduler_reports' => new InMemoryTransport], $this->application()->bus);

        new ScheduleRecorder($this->tracker(), ['reports' => $provider], null, $dispatcher)->started(new WorkerStartedEvent($worker));
        $provider->getSchedule();

        expect($dispatcher->getListeners(PreRunEvent::class))->toHaveCount(1);
    });

    it('leaves the listener that two schedules share', function (Closure $listen, bool $isFirst) {
        $dispatcher = new EventDispatcher;
        $shared = new ArrayObject;
        // Both keep their schedule, but this worker runs only one.
        $provider = static fn (): ScheduleProviderInterface => new class(static fn () => $listen($dispatcher, $shared)) implements ScheduleProviderInterface
        {
            private ?Schedule $schedule = null;

            public function __construct(private readonly Closure $listen) {}

            public function getSchedule(): Schedule
            {
                if ($this->schedule === null) {
                    $this->schedule = new Schedule;
                    ($this->listen)();
                }

                return $this->schedule;
            }
        };
        $worker = new Worker(['scheduler_reports' => new InMemoryTransport], $this->application()->bus);

        $providers = ['reports' => $provider(), 'other' => $provider()];

        new ScheduleRecorder($this->tracker(), $isFirst ? $providers : array_reverse($providers), null, $dispatcher)->started(new WorkerStartedEvent($worker));

        $listeners = $dispatcher->getListeners(PreRunEvent::class);
        expect($listeners)->toHaveCount(1)
            ->and($dispatcher->getListenerPriority(PreRunEvent::class, $listeners[0]))->toBe(8);
    })->with([
        'as a closure' => [static fn (EventDispatcher $dispatcher, ArrayObject $shared) => $dispatcher->addListener(PreRunEvent::class, $shared->count(...), 8)],
        'as an array' => [static fn (EventDispatcher $dispatcher, ArrayObject $shared) => $dispatcher->addListener(PreRunEvent::class, [$shared, 'count'], 8)],
    ])->with([true, false]);

    it('keeps the order of the listeners of the application', function (int ...$priorities) {
        $dispatcher = new EventDispatcher;
        $twice = new ArrayObject()->count(...);
        $guard = static fn () => null;
        $dispatcher->addListener(PreRunEvent::class, $guard, 10);
        foreach ($priorities as $priority) {
            $dispatcher->addListener(PreRunEvent::class, $twice, $priority);
        }
        $provider = new class($dispatcher) implements ScheduleProviderInterface
        {
            public function __construct(private readonly EventDispatcher $dispatcher) {}

            public function getSchedule(): Schedule
            {
                $this->dispatcher->addListener(PreRunEvent::class, static fn () => null);

                return new Schedule;
            }
        };
        $worker = new Worker(['scheduler_reports' => new InMemoryTransport], $this->application()->bus);

        new ScheduleRecorder($this->tracker(), ['reports' => $provider], null, $dispatcher)->started(new WorkerStartedEvent($worker));

        expect($dispatcher->getListeners(PreRunEvent::class))->toBe([$twice, $guard, $twice]);
    })->with([[20, 0], [0, 20]]);

    it('leaves each listener of a schedule as many times as Symfony adds it', function (bool $isKept, bool $isOwn) {
        $dispatcher = new EventDispatcher;
        $own = static fn () => null;
        $dispatcher->addListener(PreRunEvent::class, $own);
        // As a provider does with Symfony 7.4, whose schedule gives its listeners to the application.
        $provider = new class($dispatcher, $isKept) implements ScheduleProviderInterface
        {
            private ?Schedule $schedule = null;

            public function __construct(private readonly EventDispatcher $dispatcher, private readonly bool $isKept) {}

            public function getSchedule(): Schedule
            {
                if ($this->schedule === null || ! $this->isKept) {
                    $this->schedule = new Schedule;
                    foreach ([PreRunEvent::class, PostRunEvent::class, FailureEvent::class] as $event) {
                        $this->dispatcher->addListener($event, static fn () => null);
                    }
                }

                return $this->schedule;
            }
        };
        $worker = new Worker(['scheduler_'.($isOwn ? 'reports' : 'other') => new InMemoryTransport], $this->application()->bus);

        new ScheduleRecorder($this->tracker(), ['reports' => $provider], null, $dispatcher)->started(new WorkerStartedEvent($worker));
        if ($isOwn) {
            // Then Symfony reads it.
            $provider->getSchedule();
        }

        $added = $isOwn ? 1 : 0;
        expect($dispatcher->getListeners(PreRunEvent::class))->toHaveCount(1 + $added)->toContain($own)
            ->and($dispatcher->getListeners(PostRunEvent::class))->toHaveCount($added)
            ->and($dispatcher->getListeners(FailureEvent::class))->toHaveCount($added);
    })->with([true, false])->with([true, false]);
});
