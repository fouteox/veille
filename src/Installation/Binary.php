<?php

declare(strict_types=1);

namespace Veille\Installation;

use Closure;
use RuntimeException;

/** The veille binary of this machine, in the version of this package. */
final readonly class Binary
{
    public const string VERSION = '0.8.0'; // x-release-please-version

    private const string RELEASES = 'https://github.com/fouteox/veille/releases/download';

    private const array PUBLISHED = ['veille-linux-x86_64', 'veille-linux-arm64', 'veille-macos-arm64'];

    /**
     * @param  ?string  $configured  path of another binary, instead of the published one
     * @param  Closure(string): string  $get  the content of an address, or an exception
     */
    public function __construct(
        private Installation $installation,
        private ?string $configured,
        private Closure $get,
    ) {}

    /** Whether this machine can run it. */
    public function isAvailable(): bool
    {
        return function_exists('pcntl_exec') && ($this->configured !== null || in_array(self::name(), self::PUBLISHED, true));
    }

    /**
     * This process becomes the binary, so no PHP stays in memory and signals arrive directly.
     *
     * @param  array<array-key, mixed>  $settings  nothing else of the environment is given: it holds the secrets of the application
     * @param  callable(string): void  $announce  says that a download starts
     */
    public function run(array $settings, callable $announce, string ...$arguments): never
    {
        if (! function_exists('pcntl_exec')) {
            throw new RuntimeException('The "pcntl" PHP extension is missing on the command line. Without it, run Veille with Docker.');
        }
        $this->installation->prepare();
        $path = $this->path($announce);
        $environment = ['VEILLE_SOCKET' => $this->installation->localSocket(), 'VEILLE_DATA' => $this->installation->dataDirectory()];
        foreach ($settings as $name => $value) {
            if (is_scalar($value) && $value !== '') {
                $environment[(string) $name] = (string) $value;
            }
        }
        // Returns only if the system refuses this binary.
        @pcntl_exec($path, $arguments, $environment);
        throw new RuntimeException("$path: ".pcntl_strerror(pcntl_get_last_error()));
    }

    /**
     * Stops Veille after its current work, so that its process manager starts this version.
     *
     * @param  callable(string): void  $announce  says that a download starts
     * @return string what it did
     */
    public function restart(callable $announce): string
    {
        $this->installation->checkAccount();
        $pid = $this->installation->runningPid();
        if ($pid === null) {
            return 'No Veille of this application is running.';
        }
        // Before the stop: nothing is recorded until the new version starts.
        $this->path($announce);
        if (! posix_kill($pid, SIGTERM)) {
            throw new RuntimeException("Process $pid: ".posix_strerror(posix_get_last_error()));
        }

        return 'Veille is stopping. If a process manager runs it, it will start again.';
    }

    /**
     * Downloaded the first time.
     *
     * @param  callable(string): void  $announce  says that a download starts
     */
    public function path(callable $announce): string
    {
        if ($this->configured !== null) {
            return $this->configured;
        }
        $path = $this->installation->directory.'/veille-'.self::VERSION;
        if (! is_file($path)) {
            $announce('Downloading Veille '.self::VERSION.' (about 14 MB).');
            $this->download(self::name(), $path);
        }

        return $path;
    }

    private static function name(): string
    {
        $system = PHP_OS_FAMILY === 'Darwin' ? 'macos' : strtolower(PHP_OS_FAMILY);
        $machine = php_uname('m');

        return "veille-$system-".($machine === 'aarch64' ? 'arm64' : $machine);
    }

    /** Checked before it gets its name: an incomplete or altered file never runs. */
    private function download(string $name, string $path): void
    {
        if (! in_array($name, self::PUBLISHED, true)) {
            throw new RuntimeException("No binary is published for this machine ($name). Compile one and set its path in VEILLE_BINARY.");
        }
        $release = self::RELEASES.'/v'.self::VERSION;
        $checksum = self::checksum(($this->get)("$release/SHA256SUMS"), $name);
        $binary = ($this->get)("$release/$name");
        if (hash('sha256', $binary) !== $checksum) {
            throw new RuntimeException("$release/$name does not match its checksum.");
        }
        self::write($path, $binary);
        foreach ((array) glob($this->installation->directory.'/veille-*') as $old) {
            // Not the temporary file of another process that downloads the same version.
            if (is_string($old) && ! str_starts_with($old, $path)) {
                @unlink($old);
            }
        }
    }

    /** Leaves nothing behind when the disk is full. */
    private static function write(string $path, string $binary): void
    {
        $temporary = $path.bin2hex(random_bytes(8));
        // Closed to the others until it is complete: its checksum is already verified. On the disk before it gets its name:
        // after a power cut, an empty file would pass for the binary.
        $file = @fopen($temporary, 'x');
        $written = $file !== false && @chmod($temporary, 0700) && @fwrite($file, $binary) === strlen($binary) && @fsync($file) && fclose($file);
        if (! $written || ! @chmod($temporary, 0755) || ! @rename($temporary, $path)) {
            $reason = error_get_last()['message'] ?? 'unknown error';
            @unlink($temporary);
            throw new RuntimeException("$path cannot be written: $reason.");
        }
    }

    /** @param string $list written by sha256sum: a checksum, then two spaces or " *", then a file name */
    private static function checksum(string $list, string $name): string
    {
        $found = preg_match('~^([0-9a-f]{64}) [ *]'.preg_quote($name, '~').'$~m', $list, $match) === 1;

        return $found ? $match[1] : throw new RuntimeException("$name is missing from the SHA256SUMS file of version ".self::VERSION.'.');
    }
}
