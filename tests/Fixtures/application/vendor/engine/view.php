<?php

declare(strict_types=1);

// A dependency that throws the error of the application again, like a view engine.
function engine(int $depth, callable $callback): mixed
{
    return $depth > 0 ? engine($depth - 1, $callback) : $callback();
}
function wrap(callable $callback): void
{
    try {
        $callback();
    } catch (Throwable $error) {
        throw new LogicException('Unreadable view', 0, $error);
    }
}
function refuse(string $value): never
{
    throw new DomainException($value);
}
