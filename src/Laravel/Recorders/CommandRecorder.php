<?php

declare(strict_types=1);

namespace Veille\Laravel\Recorders;

use Illuminate\Console\Events\CommandFinished;
use Illuminate\Console\Events\CommandStarting;
use Illuminate\Support\Facades\Context;
use Veille\Entries\EntryKind;
use Veille\Entries\TraceContext;
use Veille\Recorders\EntryTracker;

/** The Artisan command of this process. One called by a request, a job or another command belongs to it. */
final class CommandRecorder
{
    /** Commands that never end, wait for a person, run tests, or whose work is already recorded as other entries. */
    private const string WORKERS = '~^(queue:(work|listen)|horizon(:work|:supervisor|:listen)?|schedule:(run|work|finish)'
        .'|octane:.+|reverb:start|pulse:(check|work)|inertia:start-ssr|mcp:start|boost:mcp|serve|dev|test|pail|tinker|db|veille(:.+)?)$~D';

    /** Commands that prepare the application when it is deployed. A success would only hide the jobs and tasks. */
    private const string DEPLOYMENT = '~^((config|event|route|view):(cache|clear)|optimize(:clear)?|cache:clear|clear-compiled'
        .'|migrate(:(fresh|install|refresh|reset|rollback|status))?|package:discover|vendor:publish|key:generate|storage:(un)?link|up|down|reload'
        .'|queue:restart|schedule:interrupt|horizon:(publish|terminate)|pulse:restart|reverb:restart)$~D';

    private bool $started = false;

    public function __construct(private readonly EntryTracker $tracker) {}

    public function register(SafeDispatcher $events): void
    {
        $events->listen(CommandStarting::class, $this->starting(...));
        $events->listen(CommandFinished::class, $this->finished(...));
    }

    private function starting(CommandStarting $event): void
    {
        $first = ! $this->started;
        $this->started = true;
        if (! $first || $this->tracker->current !== null || $event->command === ''
            || preg_match(self::WORKERS, $event->command) === 1) {
            return;
        }
        $this->tracker->interruptFor($event->input);
        $trace = TraceContext::fromArray(Context::getHidden(JobRecorder::CONTEXT));
        $startedAt = $_SERVER['REQUEST_TIME_FLOAT'] ?? null;
        $entry = $this->tracker->begin(EntryKind::Command, 'artisan '.$event->command, $trace, is_float($startedAt) ? $startedAt : null);
        // The scheduled task that started this process counts it.
        $entry->counted = $trace !== null;
        $entry->onlyFailure = preg_match(self::DEPLOYMENT, $event->command) === 1;
    }

    private function finished(CommandFinished $event): void
    {
        if ($this->tracker->isRunning($event->input)) {
            // Laravel reports the exception only after this. The end of the process finishes the entry.
            $this->tracker->release();
            $this->tracker->status = $event->exitCode === 0 ? 200 : 500;
        }
    }
}
