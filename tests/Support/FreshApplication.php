<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use Illuminate\Filesystem\Filesystem;
use RuntimeException;
use Symfony\Component\Process\Process;
use Throwable;

/** A new application, where Composer installs this package as it is published. */
final readonly class FreshApplication
{
    public string $directory;

    public string $root;

    /** The files that Composer downloads. */
    public string $package;

    /**
     * @param  string  $skeleton  what the framework gives to start an application
     * @param  string  $console  the script that runs its commands
     * @param  list<string>  $packages  what it installs with this package
     * @param  bool  $old  Composer refuses an old version that has a known vulnerability. Some applications still run it.
     */
    private function __construct(private string $skeleton, private string $console, private array $packages, private bool $old)
    {
        $this->directory = Directory::temporary();
        $this->root = "$this->directory/app";
        $this->package = "$this->directory/package";
        try {
            $this->install();
        } catch (Throwable $error) {
            $this->delete();
            throw $error;
        }
    }

    /** With Octane. The last version of Laravel by default. */
    public static function laravel(?string $version = null): self
    {
        return new self('laravel/laravel', 'artisan', ['laravel/octane', ...($version === null ? [] : ["laravel/framework:$version"])], $version !== null);
    }

    /** With the code of tests/Fixtures/symfony-application. */
    public static function symfony(string $version): self
    {
        $application = new self("symfony/skeleton:$version", 'bin/console', [
            'symfony/orm-pack', 'symfony/monolog-bundle', 'symfony/twig-bundle', 'symfony/http-client',
            'symfony/messenger', 'symfony/doctrine-messenger', 'symfony/scheduler', 'dragonmantank/cron-expression',
        ], old: true);
        new Filesystem()->copyDirectory(__DIR__.'/../Fixtures/symfony-application', $application->root);
        $application->configure(['APP_ENV' => 'prod', 'APP_SECRET' => 'secret', 'DATABASE_URL' => '"sqlite:///%kernel.project_dir%/var/data.db"']);
        $application->command([], 'cache:clear')->mustRun();

        return $application;
    }

    /** @param array<string, string> $environment */
    public function command(array $environment, string ...$arguments): Process
    {
        return new Process([PHP_BINARY, $this->console, ...$arguments], $this->root, $environment, timeout: 60);
    }

    /** @param array<string, string> $settings added to the .env file */
    public function configure(array $settings): void
    {
        foreach ($settings as $name => $value) {
            file_put_contents("$this->root/.env", "$name=$value\n", FILE_APPEND);
        }
    }

    public function delete(): void
    {
        new Filesystem()->deleteDirectory($this->directory);
    }

    private function install(): void
    {
        $this->composer(['archive', '--format=tar', "--dir=$this->directory", '--file=package'], dirname(__DIR__, 2));
        mkdir($this->package);
        // With the date of today: Composer writes that of 1970, for which OPcache keeps nothing.
        new Process(['tar', '-xmf', "$this->directory/package.tar", '-C', $this->package])->mustRun();
        $this->composer(['create-project', $this->skeleton, $this->root, '--no-dev'], $this->directory);
        // Copied, as Packagist would do: a link would find the files that are not published.
        $repository = ['type' => 'path', 'url' => $this->package, 'options' => ['symlink' => false]];
        $this->composer(['config', 'repositories.veille', json_encode($repository, JSON_THROW_ON_ERROR)], $this->root);
        $this->composer(['require', 'fouteox/veille:@dev', ...$this->packages, '--update-no-dev', '--with-all-dependencies'], $this->root);
    }

    /** @param list<string> $arguments */
    private function composer(array $arguments, string $folder): void
    {
        $process = new Process(['composer', ...$arguments, '--no-interaction', '--no-ansi'], $folder, $this->old ? ['COMPOSER_NO_BLOCKING' => '1'] : [], timeout: 300);
        if ($process->run() !== 0) {
            throw new RuntimeException($process->getErrorOutput());
        }
    }
}
