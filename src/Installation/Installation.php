<?php

declare(strict_types=1);

namespace Veille\Installation;

use RuntimeException;
use Veille\Entries\ApplicationName;
use Veille\Transport;

/** The files of the Veille that the application starts itself, in its storage folder, and the way to reach it. */
final readonly class Installation
{
    /** Where Veille listens when nothing started it here: Docker, Kubernetes or a system service. */
    private const string SHARED_SOCKET = '/run/veille/events.sock';

    /**
     * @param  string  $directory  where these files are
     * @param  mixed  $configured  the VEILLE_SOCKET setting, null without one
     * @param  ?string  $tests  value of APP_ENV when the application runs its tests, null when it does not
     * @param  string  $console  what starts a command of the application
     * @param  string  $howToEnable  what to do when the setting is empty
     */
    public function __construct(
        public string $directory,
        public mixed $configured,
        private ?string $tests,
        private string $console,
        private string $howToEnable,
    ) {}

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
            $socket === null => $this->tests === null
                ? null
                : "APP_ENV is \"$this->tests\", so nothing is recorded. Set VEILLE_SOCKET to record this environment too.",
            ! is_string($socket) || $socket === '' => 'VEILLE_SOCKET is empty, so nothing is recorded. '.$this->howToEnable,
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

    /** What sends the entries there. */
    public function transport(string $application, bool $fpmPersistent = false): Transport
    {
        return new Transport($this->socket(), $fpmPersistent, $this->configured === null ? $this->localSocket() : null, ApplicationName::encode($application));
    }

    /** The first thing that stands between this process and Veille. */
    public function obstacle(): ?string
    {
        $socket = $this->socket();
        if (strlen($socket) > Transport::MAX_PATH_BYTES) {
            return 'the path of the socket is longer than '.Transport::MAX_PATH_BYTES.' bytes. Install Veille in a shorter path.';
        }
        $folder = '';
        foreach (explode('/', trim(dirname($socket), '/')) as $name) {
            $folder .= '/'.$name;
            if (! is_dir($folder)) {
                return "$folder does not exist. Run $this->console veille or, if Veille runs elsewhere, check that this folder is visible from here.";
            }
            if (! is_executable($folder)) {
                return "$folder is closed to this account.";
            }
        }
        if (! file_exists($socket)) {
            return "$socket does not exist. Veille has not started.";
        }
        if (! is_writable($socket)) {
            return "$socket is closed to this account.";
        }
        if (@stream_socket_client('unix://'.$socket, $code, $message, 1) === false) {
            return "$socket: $message. Check that Veille is running.";
        }

        return null;
    }

    /** Whether something already runs Veille for this application. */
    public function isRunning(): bool
    {
        // A stopped Veille leaves its socket. "open_basedir" may forbid this folder, and this runs in each command.
        return @stream_socket_client('unix://'.$this->socket(), timeout: 0.1) !== false;
    }

    /** The binary holds a lock on this file: without it, the number may be that of another process. */
    public function runningPid(): ?int
    {
        $path = $this->pidFile();
        $file = is_file($path) ? fopen($path, 'r') : false;
        if ($file === false || flock($file, LOCK_SH | LOCK_NB)) {
            return null;
        }
        $pid = (int) stream_get_contents($file);

        return $pid > 0 ? $pid : null;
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
