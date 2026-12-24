<?php

declare(strict_types=1);

namespace Veille\Installation;

use RuntimeException;

/** The files of "php artisan veille", in the storage folder of the application. */
final readonly class Installation
{
    /** Where Veille listens when nothing started it here: Docker, Kubernetes or a system service. */
    private const string SHARED_SOCKET = '/run/veille/events.sock';

    public string $directory;

    /** The setting of the application, null without one. Read once: each config() costs 8,000 instructions. */
    public mixed $configured;

    public function __construct()
    {
        $this->directory = storage_path('veille');
        $this->configured = config('veille.socket');
    }

    /** Out of the repository of the application. The account of PHP must cross this folder to reach the socket. */
    public function prepare(): void
    {
        $this->checkAccount();
        if (! is_dir($this->directory)) {
            mkdir($this->directory, recursive: true);
            chmod($this->directory, 0711);
        }
        // Someone else may have created the folder: it will hold the password and the keys.
        if (! is_file($this->directory.'/.gitignore')) {
            file_put_contents($this->directory.'/.gitignore', "*\n");
        }
    }

    /** Veille keeps its files to its own account: under another one, everything ends with "permission denied". */
    public function checkAccount(): void
    {
        $closed = array_find(
            [$this->directory, $this->dataDirectory(), $this->pidFile()],
            static fn (string $path): bool => file_exists($path) && ! is_writable($path) && fileowner($path) !== posix_geteuid(),
        );
        if ($closed !== null) {
            $owner = (int) fileowner($closed);
            $name = posix_getpwuid($owner)['name'] ?? $owner;
            throw new RuntimeException("$closed belongs to the $name account. Run this command under that account, or give $this->directory to yours with chown -R.");
        }
    }

    /** Why nothing is recorded, null when it is. */
    public function whyDisabled(): ?string
    {
        $socket = $this->configured;

        return match (true) {
            // The tests of an application are not its traffic.
            $socket === null => app()->runningUnitTests()
                ? 'APP_ENV is "testing", so nothing is recorded. Set VEILLE_SOCKET to record this environment too.'
                : null,
            ! is_string($socket) || $socket === '' => 'VEILLE_SOCKET is empty, so nothing is recorded. Remove this line from .env, then run php artisan config:clear.',
            ! str_starts_with($socket, '/') => 'VEILLE_SOCKET must be an absolute path.',
            default => null,
        };
    }

    /** Where to send the entries. Veille leaves its PID file here once it has started for this application. */
    public function socket(): string
    {
        $socket = $this->configured ?? (is_file($this->pidFile()) ? $this->localSocket() : self::SHARED_SOCKET);

        return is_string($socket) ? $socket : '';
    }

    /** Whether something already runs Veille for this application. */
    public function isRunning(): bool
    {
        // A stopped Veille leaves its socket. "open_basedir" may forbid this folder, and this runs in each Artisan command.
        return @stream_socket_client('unix://'.$this->socket(), timeout: 0.1) !== false;
    }

    public function localSocket(): string
    {
        return $this->directory.'/events.sock';
    }

    public function pidFile(): string
    {
        return $this->localSocket().'.pid';
    }

    public function dataDirectory(): string
    {
        return $this->directory.'/data';
    }
}
