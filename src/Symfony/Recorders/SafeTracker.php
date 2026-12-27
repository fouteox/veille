<?php

declare(strict_types=1);

namespace Veille\Symfony\Recorders;

use Closure;
use Throwable;
use Veille\Entries\Entry;
use Veille\Entries\Origin;
use Veille\Installation\Installation;
use Veille\Recorders\EntryTracker;
use Veille\Symfony\Environment;
use WeakReference;

/** The way of every recorder to the entries. A failure of Veille never reaches the application. */
final readonly class SafeTracker
{
    /** Null when nothing is recorded. */
    private ?EntryTracker $tracker;

    /** @param string $release the deployed version, unless a setting gives it */
    public function __construct(Installation $installation, CurrentUser $user, string $root, string $release)
    {
        try {
            $this->tracker = $installation->whyDisabled() === null ? self::tracker($installation, $user, $root, $release) : null;
        } catch (Throwable) {
            $this->tracker = null;
        }
        if ($this->isRecording()) {
            // PHP keeps this function until then, but a process may start its application again: it must not keep this one.
            $self = WeakReference::create($this);
            register_shutdown_function(static fn () => $self->get()?->record(static fn (EntryTracker $tracker) => $tracker->processEnded()));
        }
    }

    public function isRecording(): bool
    {
        return $this->tracker !== null;
    }

    /** The entry in progress, if any. */
    public function current(): ?Entry
    {
        return $this->tracker?->current;
    }

    /** @param Closure(EntryTracker): mixed $record not called when nothing is recorded */
    public function record(Closure $record): void
    {
        if ($this->tracker === null) {
            return;
        }
        try {
            $record($this->tracker);
        } catch (Throwable) {
        }
    }

    /** As record(), without creating a function for each query. */
    public function query(int $durationUs, string $sql, string $database, ?Throwable $error): void
    {
        try {
            $this->tracker?->current?->query($durationUs, $sql, $database, $error);
        } catch (Throwable) {
        }
    }

    private static function tracker(Installation $installation, CurrentUser $user, string $root, string $release): EntryTracker
    {
        $server = Environment::get('VEILLE_SERVER_NAME') ?? '';
        $settings = [
            'sample_percent' => Environment::get('VEILLE_SAMPLE_PERCENT'),
            'mask_messages' => Environment::isOn('VEILLE_MASK_MESSAGES'),
            'logs' => Environment::isOn('VEILLE_LOGS'),
        ];

        return new EntryTracker(
            $installation->transport(Environment::get('VEILLE_APP_NAME') ?? '', Environment::isOn('VEILLE_FPM_PERSISTENT')),
            new Origin($server === '' ? (string) gethostname() : $server, Environment::get('VEILLE_RELEASE') ?? $release, $root),
            static fn (): array => $settings,
            $user->fingerprint(...),
        );
    }
}
