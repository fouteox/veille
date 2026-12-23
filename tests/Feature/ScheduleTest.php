<?php

declare(strict_types=1);

use Illuminate\Console\Events\CommandStarting;
use Illuminate\Support\Facades\Schedule;
use Symfony\Component\Console\Input\ArrayInput;
use Symfony\Component\Console\Output\NullOutput;

it('does not announce the tasks that wait for the end of the maintenance', function () {
    config(['app.maintenance.driver' => 'array']);
    Schedule::call(fn () => null)->name('stopped');
    Schedule::call(fn () => null)->name('urgent')->evenInMaintenanceMode();
    app()->maintenanceMode()->activate([]);

    event(new CommandStarting('schedule:run', new ArrayInput([]), new NullOutput));

    expect($this->frames()->schedule()->tasks())->toHaveKey('urgent')->not->toHaveKey('stopped');
});
