<?php

declare(strict_types=1);

namespace Veille\Symfony\Console;

use Override;
use Symfony\Component\Console\Attribute\AsCommand;
use Symfony\Component\Console\Command\Command;
use Symfony\Component\Console\Input\InputInterface;
use Symfony\Component\Console\Output\OutputInterface;
use Symfony\Component\Console\Style\SymfonyStyle;
use Throwable;
use Veille\Installation\Binary;

#[AsCommand('veille:restart', 'Stop Veille after its current work, so that its process manager starts the new version')]
final class RestartCommand extends Command
{
    public function __construct(private readonly Binary $binary)
    {
        parent::__construct();
    }

    #[Override]
    protected function execute(InputInterface $input, OutputInterface $output): int
    {
        $style = new SymfonyStyle($input, $output);
        try {
            $done = $this->binary->restart($style->info(...));
        } catch (Throwable $error) {
            $style->error('Veille was not stopped. '.$error->getMessage());

            return self::FAILURE;
        }
        $style->info($done);

        return self::SUCCESS;
    }
}
