<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use Closure;
use RuntimeException;
use Symfony\Component\Process\Process;

/** The processes that last as long as a test. One that dies is started again, as a process manager would do. */
final class Processes
{
    /** @var array<int, Process> */
    private array $processes = [];

    public function start(Process $process): Process
    {
        $process->setTimeout(null)->start();

        return $this->processes[] = $process;
    }

    /** @param Closure(): bool $condition */
    public function waitUntil(Closure $condition, float $seconds = 20): void
    {
        $limit = microtime(true) + $seconds;
        while (! $condition()) {
            if (microtime(true) > $limit) {
                throw new RuntimeException("Nothing after $seconds seconds\n".$this->output());
            }
            foreach ($this->processes as $index => $process) {
                if (! $process->isRunning()) {
                    $this->processes[$index] = $process->restart();
                }
            }
            usleep(50_000);
        }
    }

    /** The last started stops first: Horizon needs Redis to end its workers. */
    public function stop(): void
    {
        foreach (array_reverse($this->processes) as $process) {
            $process->stop(15);
        }
        $this->processes = [];
    }

    private function output(): string
    {
        $text = '';
        foreach ($this->processes as $process) {
            $text .= $process->getCommandLine()."\n".substr($process->getOutput().$process->getErrorOutput(), -800)."\n";
        }

        return $text;
    }
}
