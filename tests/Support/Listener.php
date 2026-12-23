<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use RuntimeException;

/** Takes the place of Veille on a Unix socket: accepts, reads what has come, never answers. */
final class Listener
{
    /** @var resource */
    private readonly mixed $socket;

    /** @var list<resource> */
    private array $connections = [];

    /** @var array<int, string> what each connection has sent */
    private array $received = [];

    /** @param int $backlog how many connections may wait to be accepted */
    public function __construct(private readonly string $path, int $backlog = 1024)
    {
        $socket = stream_socket_server('unix://'.$path, context: stream_context_create(['socket' => ['backlog' => $backlog]]));
        if ($socket === false) {
            throw new RuntimeException("Cannot listen on $path");
        }
        stream_set_blocking($socket, false);
        // PHP-FPM runs under another account.
        chmod($path, 0777);
        $this->socket = $socket;
    }

    /** @return int how many connections have come since the last call */
    public function accept(): int
    {
        $before = count($this->connections);
        // Without a warning when none is waiting.
        $ready = [$this->socket];
        $none = null;
        while (stream_select($ready, $none, $none, 0) === 1 && ($connection = stream_socket_accept($this->socket, 0)) !== false) {
            stream_set_blocking($connection, false);
            $this->connections[] = $connection;
        }

        return count($this->connections) - $before;
    }

    /** What the last connection has sent since the last call. */
    public function read(): string
    {
        $connection = array_last($this->connections);

        return $connection === null ? '' : (string) stream_get_contents($connection);
    }

    /** Whether the other side has closed the last connection. */
    public function isClosed(): bool
    {
        $connection = array_last($this->connections);

        return $connection !== null && fread($connection, 1) === '' && feof($connection);
    }

    /** Goes back to the connection that came before the last one. */
    public function forgetLast(): void
    {
        array_pop($this->connections);
    }

    /** All that has come, connection by connection. */
    public function frames(): Frames
    {
        $this->bytes();

        return new Frames(array_merge(...array_map(Frame::all(...), array_values($this->received))));
    }

    /** All that has come, connection by connection. */
    public function bytes(): string
    {
        $this->accept();
        foreach ($this->connections as $index => $connection) {
            $this->received[$index] = ($this->received[$index] ?? '').stream_get_contents($connection);
        }

        return implode('', $this->received);
    }

    public function stop(): void
    {
        $this->connections = [];
        fclose($this->socket);
        unlink($this->path);
    }
}
