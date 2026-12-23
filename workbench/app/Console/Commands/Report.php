<?php

declare(strict_types=1);

namespace Workbench\App\Console\Commands;

use Illuminate\Console\Attributes\Signature;
use Illuminate\Console\Command;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Artisan;
use InvalidArgumentException;
use LogicException;
use Workbench\App\Jobs\Silent;
use Workbench\App\Support\Database;
use Workbench\App\Support\Memory;
use Workbench\App\Support\Service;

/** Its argument chooses how it ends. */
#[Signature('report {end} {--token=}')]
final class Report extends Command
{
    public function handle(): int
    {
        Database::read('id', 2);
        $service = (string) getenv('WORKBENCH_SERVICE');

        return match ($this->argument('end')) {
            'success' => self::SUCCESS,
            'failure' => 3,
            'exception' => throw new LogicException('Refused'),
            'exit' => exit(0),
            'memory' => Memory::exhaust(),
            'afterwards' => $this->continueAfterwards(),
            'calls' => $this->callOthers(),
            'laravel' => Service::throughLaravel($service),
            'package' => Service::throughPackage($service),
            default => throw new InvalidArgumentException('Unknown end'),
        };
    }

    /** Laravel runs it once the command is over. */
    private function continueAfterwards(): int
    {
        app()->terminating(fn () => Database::read('id', 2));

        return self::SUCCESS;
    }

    /** Neither the commands called here nor the simulated request are entries. The job is. */
    private function callOthers(): int
    {
        $this->callSilently('report', ['end' => 'success']);
        Artisan::call('report', ['end' => 'success']);
        app()->handle(Request::create('/missing'));
        dispatch_sync(new Silent);

        return self::SUCCESS;
    }
}
