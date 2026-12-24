<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use Illuminate\Filesystem\Filesystem;
use RuntimeException;
use Symfony\Component\Process\Process;
use Throwable;

/** A new Laravel application with Octane, where Composer installs this package as it is published. */
final readonly class FreshApplication
{
    public string $directory;

    public string $root;

    /** The files that Composer downloads. */
    public string $package;

    /** @param ?string $laravel the version of the framework, the last one by default */
    public function __construct(private ?string $laravel = null)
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

    /** @param array<string, string> $environment */
    public function artisan(array $environment, string ...$arguments): Process
    {
        return new Process([PHP_BINARY, 'artisan', ...$arguments], $this->root, $environment, timeout: 60);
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
        $this->composer(['create-project', 'laravel/laravel', $this->root, '--no-dev'], $this->directory);
        // Copied, as Packagist would do: a link would find the files that are not published.
        $repository = ['type' => 'path', 'url' => $this->package, 'options' => ['symlink' => false]];
        $this->composer(['config', 'repositories.veille', json_encode($repository, JSON_THROW_ON_ERROR)], $this->root);
        $packages = ['fouteox/veille:@dev', 'laravel/octane', ...($this->laravel === null ? [] : ["laravel/framework:$this->laravel"])];
        $this->composer(['require', ...$packages, '--update-no-dev', '--with-all-dependencies'], $this->root);
    }

    /** @param list<string> $arguments */
    private function composer(array $arguments, string $folder): void
    {
        // Composer refuses an old version that has a known vulnerability. Some applications still run it.
        $environment = $this->laravel === null ? [] : ['COMPOSER_NO_BLOCKING' => '1'];
        $process = new Process(['composer', ...$arguments, '--no-interaction', '--no-ansi'], $folder, $environment, timeout: 300);
        if ($process->run() !== 0) {
            throw new RuntimeException($process->getErrorOutput());
        }
    }
}
