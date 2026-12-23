<?php

declare(strict_types=1);

namespace Workbench\App\Support;

use Illuminate\Support\Facades\DB;

final class Database
{
    /** Runs the same query several times, with other values. */
    public static function read(string $column, int $times): void
    {
        for ($i = 0; $i < $times; $i++) {
            DB::select("select $column from users where id = ?", [$i]);
        }
    }
}
