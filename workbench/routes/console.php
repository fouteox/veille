<?php

declare(strict_types=1);

use Illuminate\Support\Facades\Artisan;
use Illuminate\Support\Facades\Schedule;
use Workbench\App\Jobs\Silent;
use Workbench\App\Support\Canary;
use Workbench\App\Support\Database;

// A name close to those of Laravel, for some work of the application.
Artisan::command('migrate:customers', fn () => Database::read('id', 2));

$secret = '--token='.Canary::VALUE;
Schedule::command('about --only=environment');
Schedule::command("missing:command $secret");
Schedule::command("report exception $secret");
Schedule::command("missing:background $secret")->runInBackground();
Schedule::exec('true')->runInBackground()->name('rotation');
Schedule::exec('PASSWORD='.Canary::VALUE.' true');
Schedule::exec('/usr/bin/env true "artisan '.Canary::VALUE.'"');
Schedule::job(new Silent, connection: 'sync');
Schedule::call(fn () => Database::read('id', 2))->name('cleaning of client@example.test');
Schedule::call(fn () => false);
Schedule::call(fn () => throw new LogicException('Refused'))->name('export');
// Announced but not run today.
Schedule::call(fn () => null)->name('rare')->yearly();
// A date that does not exist: Laravel never runs it, and the others are still announced.
Schedule::call(fn () => null)->name('February 31')->cron('0 0 31 2 *');
// The same names as tasks above, which take their schedule, and that of the tasks of another machine, which change nothing.
Schedule::command('missing:command --yearly')->yearly();
Schedule::command('missing:background --yearly')->yearly();
Schedule::command('report --hourly')->hourly()->environments('elsewhere');
// Reserved for another machine.
Schedule::call(fn () => null)->name('elsewhere')->environments('elsewhere');
// It runs, but what follows its end fails, in the other process.
Schedule::command('about')->runInBackground()->name('backup')
    ->after(fn () => throw new LogicException('Refused'));
// Refused before its start: no other process will give its result.
Schedule::command('about')->runInBackground()->name('sending')
    ->before(fn () => throw new LogicException('Refused'));
// Already running elsewhere, or refused by its condition: nothing runs.
$running = Schedule::call(fn () => null)->name('running')->withoutOverlapping();
$running->skip(function () use ($running): bool {
    $running->mutex->create($running);

    return false;
});
Schedule::call(fn () => null)->name('refused')->when(false);
