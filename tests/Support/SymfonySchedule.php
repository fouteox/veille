<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use Override;
use Symfony\Component\Scheduler\Attribute\AsSchedule;
use Symfony\Component\Scheduler\RecurringMessage;
use Symfony\Component\Scheduler\Schedule;
use Symfony\Component\Scheduler\ScheduleProviderInterface;

/** The scheduled tasks of the Symfony application, given by a test. */
#[AsSchedule]
final class SymfonySchedule implements ScheduleProviderInterface
{
    private ?Schedule $schedule = null;

    #[Override]
    public function getSchedule(): Schedule
    {
        return $this->schedule ??= new Schedule;
    }

    public function add(RecurringMessage ...$tasks): void
    {
        foreach ($tasks as $task) {
            $this->getSchedule()->add($task);
        }
    }
}
