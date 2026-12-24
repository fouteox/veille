<?php

declare(strict_types=1);

namespace Veille;

use Throwable;

/**
 * Unix stream to Veille. One write per entry, without waiting, and nothing is sent twice, unless the kernel
 * refused everything because Veille restarted. What cannot be sent is counted, then dropped. No exception
 * leaves this class.
 */
final class Transport
{
    /** Linux gives 108 bytes to sockaddr_un, with the final zero. macOS gives 104. */
    public const int MAX_PATH_BYTES = PHP_OS_FAMILY === 'Darwin' ? 103 : 107;

    /** What Linux gives to a stream by default. macOS gives 8 KiB, less than one error with its stack. */
    private const int BUFFER_BYTES = 212_992;

    /** Time left to Veille after it refused a connection. */
    private const int RETRY_NS = 100_000_000;

    /** Veille closes a silent stream after 60 seconds. It is opened again before that. */
    private const int IDLE_NS = 30_000_000_000;

    /** The report of the losses stops there: beyond 262,144 failed sends, the count is a minimum. */
    private const int MAX_REPORT_BYTES = 1 << 20;

    /** @var resource|null */
    private mixed $stream = null;

    private ?int $owner = null;

    private int $sentAt = 0;

    private int $retryAt = 0;

    /** The connection outlives the request, in the PHP-FPM process, which may serve several applications. */
    private readonly bool $persistent;

    /**
     * @param  bool  $fpmPersistent  keep the connection between two PHP-FPM requests, if the application has a name
     * @param  ?string  $localPath  socket to move to as soon as "php artisan veille" has started, even after this process
     * @param  string  $name  the frame that names the application, which begins each send
     */
    public function __construct(
        private string $path,
        bool $fpmPersistent = false,
        private ?string $localPath = null,
        private readonly string $name = '',
    ) {
        $this->persistent = $fpmPersistent && $name !== '' && PHP_SAPI === 'fpm-fcgi';
    }

    /** @param int $events how many events these bytes hold, to count a loss */
    public function send(string $bytes, int $events = 1): bool
    {
        // Another request may have opened a persistent stream: say the name again, rather than guess. It is not a loss.
        $sent = (self::quietly(fn (): int => $this->write($this->name.$bytes)) ?? 0) - strlen($this->name);
        if ($sent === strlen($bytes)) {
            return true;
        }
        self::quietly(fn () => $this->report(max(1, $events - self::completeFrames($bytes, $sent))));

        return false;
    }

    /**
     * "@" would still call the error handler of the application, which may write to a log.
     *
     * @template T
     *
     * @param  callable(): T  $callback
     * @return T|null null after an exception
     */
    private static function quietly(callable $callback): mixed
    {
        set_error_handler(static fn (): bool => true);
        try {
            return $callback();
        } catch (Throwable) {
            return null;
        } finally {
            restore_error_handler();
        }
    }

    /** Veille reads the frames that are complete, at the start of a send that was cut. */
    private static function completeFrames(string $bytes, int $sent): int
    {
        $frames = $offset = 0;
        while ($offset + 2 <= $sent) {
            $offset += 2 + (ord($bytes[$offset]) << 8 | ord($bytes[$offset + 1]));
            $frames += $offset <= $sent ? 1 : 0;
        }

        return $frames;
    }

    /**
     * Leaves the count in a file that Veille reads when it is back: under PHP-FPM, a counter in memory
     * would go with the request. Appending four bytes is atomic between processes.
     */
    private function report(int $events): void
    {
        if (! str_starts_with($this->path, '/') || strlen($this->path) > self::MAX_PATH_BYTES) {
            return;
        }
        $path = $this->path.'.lost';
        // Its folder belongs to another account: a link would lead to a file of the application, and a pipe would block it.
        clearstatcache(true, $path);
        $file = is_link($path) ? false : fopen($path, 'abn');
        // Veille locks the file while it empties it. Do not wait more than a few milliseconds.
        for ($try = 0; $file !== false && $try < 5; $try++) {
            if (flock($file, LOCK_SH | LOCK_NB)) {
                $opened = fstat($file);
                clearstatcache(true, $path);
                // A link may have come between the check and the opening.
                if ($opened !== false && $opened['ino'] === (lstat($path)['ino'] ?? null) && $opened['size'] < self::MAX_REPORT_BYTES) {
                    fwrite($file, pack('N', $events));
                }

                return;
            }
            usleep(200);
        }
    }

    /** @return int bytes taken by the kernel */
    private function write(string $bytes): int
    {
        $this->forgetParentProcess();
        $this->moveToLocalSocket();
        $now = hrtime(true);
        if ($this->stream !== null && $now - $this->sentAt >= self::IDLE_NS) {
            $this->stream = null;
        }
        $this->stream ??= $now < $this->retryAt ? null : $this->connect($now);
        if ($this->stream === null) {
            return 0;
        }
        $this->sentAt = $now;
        // PHP ignores SIGPIPE. Zero means that the buffer is full: nothing was sent, and the stream is still good.
        $written = fwrite($this->stream, $bytes);
        if ($written === false) {
            // Veille restarted since the last send. The kernel took nothing: trying once more cannot send twice.
            $this->close();
            $this->stream = $this->connect($now);
            $written = $this->stream === null ? 0 : fwrite($this->stream, $bytes);
        }
        // Veille is gone or the frame is cut: the next send opens a new stream.
        if ($written === false || ($written > 0 && $written < strlen($bytes))) {
            $this->close();
        }

        return (int) $written;
    }

    /** After a fork, the copy of the stream is dropped without closing that of the parent. */
    private function forgetParentProcess(): void
    {
        $pid = (int) getmypid();
        if ($pid !== $this->owner) {
            $this->owner = $pid;
            $this->stream = null;
            $this->retryAt = 0;
        }
    }

    /** A worker may start before Veille, as with "composer dev". */
    private function moveToLocalSocket(): void
    {
        $path = $this->localPath;
        if ($path === null || ! is_file($path.'.pid')) {
            return;
        }
        $this->localPath = null;
        $this->close();
        $this->path = $path;
        $this->retryAt = 0;
    }

    /**
     * Without waiting: a full queue of connections refuses at once.
     *
     * @return resource|null
     */
    private function connect(int $now): mixed
    {
        $flags = STREAM_CLIENT_CONNECT | STREAM_CLIENT_ASYNC_CONNECT | ($this->persistent ? STREAM_CLIENT_PERSISTENT : 0);
        if (strlen($this->path) <= self::MAX_PATH_BYTES) {
            $stream = stream_socket_client('unix://'.$this->path, timeout: 0, flags: $flags);
            if ($stream !== false && stream_set_blocking($stream, false)) {
                self::enlargeBuffer($stream);

                return $stream;
            }
        }
        $this->retryAt = $now + self::RETRY_NS;

        return null;
    }

    /** @param resource $stream */
    private static function enlargeBuffer(mixed $stream): void
    {
        if (PHP_OS_FAMILY === 'Darwin' && extension_loaded('sockets') && ($socket = socket_import_stream($stream)) !== false) {
            socket_set_option($socket, SOL_SOCKET, SO_SNDBUF, self::BUFFER_BYTES);
        }
    }

    private function close(): void
    {
        if ($this->stream !== null && $this->persistent) {
            // Without this, PHP would use the same stream again in the next request.
            fclose($this->stream);
        }
        $this->stream = null;
    }
}
