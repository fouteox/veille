<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use RuntimeException;

final class Port
{
    /** A TCP port that nobody uses. */
    public static function free(): int
    {
        $socket = stream_socket_server('tcp://127.0.0.1:0');
        $name = $socket === false ? false : stream_socket_get_name($socket, false);
        if ($socket === false || $name === false) {
            throw new RuntimeException('No free port');
        }
        fclose($socket);

        return (int) substr($name, strlen('127.0.0.1:'));
    }

    public static function isOpen(string $address): bool
    {
        // Refused until the server is ready: this is not worth a warning.
        $connection = @stream_socket_client("tcp://$address", timeout: 1);
        if ($connection === false) {
            return false;
        }
        fclose($connection);

        return true;
    }
}
