<?php

declare(strict_types=1);

namespace Veille\Symfony\Console;

use Override;
use SensitiveParameter;
use Symfony\Component\Console\Command\Command;
use Symfony\Component\Console\Input\InputArgument;
use Symfony\Component\Console\Input\InputInterface;
use Symfony\Component\Console\Input\InputOption;
use Symfony\Component\Console\Output\OutputInterface;
use Symfony\Component\Console\Style\SymfonyStyle;
use Throwable;
use Veille\Installation\Binary;

/** A command given to the binary, which takes the place of this process. */
final class BinaryCommand extends Command
{
    /** By subcommand of the binary. Without one, it starts. */
    public const array DESCRIPTIONS = [
        '' => 'Start Veille, or the relay to another server',
        'url' => 'Show the address of the dashboard, with its password',
        'test-alerts' => 'Send a test message to each alert channel',
        'relay-env' => 'Print the settings that let the relay of another server send to this one',
        'mcp' => 'Print the settings that let a coding assistant read what Veille knows',
    ];

    /** @param array<string, ?string> $settings given to the binary */
    public function __construct(private readonly Binary $binary, #[SensitiveParameter] private readonly array $settings, private readonly string $subcommand)
    {
        parent::__construct();
    }

    #[Override]
    protected function configure(): void
    {
        match ($this->subcommand) {
            'relay-env' => $this->addArgument('host', InputArgument::REQUIRED, 'Address of this server, as seen by the other one'),
            'mcp' => $this->addOption('revoke', mode: InputOption::VALUE_NONE, description: 'Close this access'),
            default => null,
        };
    }

    #[Override]
    protected function execute(InputInterface $input, OutputInterface $output): int
    {
        $style = new SymfonyStyle($input, $output);
        $host = $input->hasArgument('host') ? $input->getArgument('host') : null;
        $arguments = [
            ...($this->subcommand === '' ? [] : [$this->subcommand]),
            ...(is_string($host) ? [$host] : []),
            ...($input->hasOption('revoke') && $input->getOption('revoke') === true ? ['--revoke'] : []),
        ];
        try {
            $this->binary->run($this->settings, $style->info(...), ...$arguments);
        } catch (Throwable $error) {
            $style->error($error->getMessage());

            return self::FAILURE;
        }
    }
}
