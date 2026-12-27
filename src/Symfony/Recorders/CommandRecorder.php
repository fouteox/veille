<?php

declare(strict_types=1);

namespace Veille\Symfony\Recorders;

use Override;
use Symfony\Component\Console\ConsoleEvents;
use Symfony\Component\Console\Event\ConsoleCommandEvent;
use Symfony\Component\Console\Event\ConsoleErrorEvent;
use Symfony\Component\Console\Event\ConsoleTerminateEvent;
use Symfony\Component\EventDispatcher\EventSubscriberInterface;
use Veille\Entries\EntryKind;
use Veille\Recorders\EntryTracker;

/** The console command of this process. One called by a request, a message or another command belongs to it. */
final class CommandRecorder implements EventSubscriberInterface
{
    /** Commands that never end, wait for a person, show something about the code, or whose work is recorded as other entries. */
    private const string WORKERS = '~^(messenger:(consume|failed:.+|stats)|server:(dump|log|run|start|status|stop)|swoole:server:.+|debug:.+|lint:.+|make:.+|router:match'
        .'|config:dump-reference|security:hash-password|mcp:server|about|list|help|completion|_complete|veille(:.+)?)$~D';

    /** Commands that prepare the application when it is deployed. A success would only hide the messages and tasks. */
    private const string DEPLOYMENT = '~^(cache:(clear|warmup|pool:(clear|delete|invalidate-tags|list))|assets:install|error:dump|asset-map:compile|importmap:.+|sass:build|tailwind:build|dotenv:dump|secrets:.+'
        .'|doctrine:(migrations|schema|database|cache):.+|messenger:(setup-transports|stop-workers))$~D';

    private bool $started = false;

    public function __construct(private readonly SafeTracker $tracker) {}

    #[Override]
    public static function getSubscribedEvents(): array
    {
        return [
            ConsoleEvents::COMMAND => ['starting', 4096],
            // Last: the application may decide that an error is not one.
            ConsoleEvents::ERROR => ['failed', -4096],
            ConsoleEvents::TERMINATE => ['finished', -4096],
        ];
    }

    public function starting(ConsoleCommandEvent $event): void
    {
        $first = ! $this->started;
        $this->started = true;
        $name = $event->getCommand()?->getName() ?? '';
        if (! $first || $name === '' || preg_match(self::WORKERS, $name) === 1) {
            return;
        }
        $this->tracker->record(static function (EntryTracker $tracker) use ($event, $name): void {
            if ($tracker->current !== null) {
                return;
            }
            $tracker->interruptFor($event->getInput());
            $startedAt = $_SERVER['REQUEST_TIME_FLOAT'] ?? null;
            $entry = $tracker->begin(EntryKind::Command, 'console '.$name, startedAt: is_float($startedAt) ? $startedAt : null);
            $entry->onlyFailure = preg_match(self::DEPLOYMENT, $name) === 1;
        });
    }

    public function failed(ConsoleErrorEvent $event): void
    {
        $this->tracker->record(static function (EntryTracker $tracker) use ($event): void {
            if ($event->getExitCode() !== 0 && $tracker->isRunning($event->getInput())) {
                $tracker->report($event->getError());
            }
        });
    }

    public function finished(ConsoleTerminateEvent $event): void
    {
        $this->tracker->record(static function (EntryTracker $tracker) use ($event): void {
            if ($tracker->isRunning($event->getInput())) {
                // The end of the process finishes the entry.
                $tracker->release();
                $tracker->status = $event->getExitCode() === 0 ? 200 : 500;
            }
        });
    }
}
