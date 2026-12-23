<?php

declare(strict_types=1);

function page(string $value): void
{
    refuse($value);
}

// The application is far behind the calls of its dependencies.
function farPage(callable $callback): void
{
    engine(30, $callback);
}
