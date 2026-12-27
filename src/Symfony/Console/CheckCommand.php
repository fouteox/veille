<?php

declare(strict_types=1);

namespace Veille\Symfony\Console;

use Override;
use Symfony\Component\Console\Attribute\AsCommand;
use Symfony\Component\Console\Command\Command;
use Symfony\Component\Console\Input\InputInterface;
use Symfony\Component\Console\Output\OutputInterface;
use Symfony\Component\Console\Style\SymfonyStyle;
use Veille\Installation\Check;
use Veille\Installation\Installation;

#[AsCommand('veille:check', 'Check that this system account can reach Veille')]
final class CheckCommand extends Command
{
    /** @param ?string $server the address of the server, when Veille is a relay here */
    public function __construct(private readonly Installation $installation, private readonly ?string $server)
    {
        parent::__construct();
    }

    #[Override]
    protected function execute(InputInterface $input, OutputInterface $output): int
    {
        $style = new SymfonyStyle($input, $output);
        $check = Check::run($this->installation, $this->server);
        if (! $check->succeeded) {
            $style->error($check->message);

            return self::FAILURE;
        }
        $style->info($check->message);
        if ($check->warning !== null) {
            $style->warning($check->warning);
        }

        return self::SUCCESS;
    }
}
