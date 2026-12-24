<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use Closure;
use GuzzleHttp\Client;
use Illuminate\Filesystem\Filesystem;
use Illuminate\Support\Sleep;
use MessagePack\Exception\InsufficientDataException;
use Symfony\Component\Process\Process;

/** The workbench application in real processes, with a place of its own on the disk. */
final class Application
{
    /** The Laravel application of Testbench, that testbench.yaml completes. */
    public const string ROOT = __DIR__.'/../../vendor/orchestra/testbench-core/laravel';

    public readonly string $directory;

    public private(set) Listener $veille;

    /** @var array<string, string> */
    public readonly array $environment;

    public readonly Processes $processes;

    /** @param array<string, string> $environment */
    public function __construct(array $environment = [])
    {
        $this->processes = new Processes;
        $this->directory = Directory::temporary();
        foreach (['framework/cache/data', 'framework/sessions', 'framework/views', 'logs'] as $folder) {
            mkdir("$this->directory/storage/$folder", recursive: true);
        }
        touch("$this->directory/database.sqlite");
        $this->veille = new Listener("$this->directory/events.sock");
        $this->environment = [
            'TESTBENCH_WORKING_PATH' => dirname(__DIR__, 2),
            'LARAVEL_STORAGE_PATH' => "$this->directory/storage",
            'APP_ENV' => 'production',
            'CACHE_STORE' => 'file',
            'DB_CONNECTION' => 'sqlite',
            'DB_DATABASE' => "$this->directory/database.sqlite",
            'LOG_CHANNEL' => 'single',
            'MAIL_MAILER' => 'array',
            'VEILLE_SOCKET' => "$this->directory/events.sock",
            'VEILLE_SERVER_NAME' => 'test-1',
            'VEILLE_RELEASE' => 'v7',
            ...$environment,
        ];
        $this->artisan('migrate', '--force', '--path=migrations')->mustRun();
    }

    /** A command to run. */
    public function artisan(string ...$arguments): Process
    {
        return new Process([PHP_BINARY, 'artisan', ...$arguments], self::ROOT, $this->environment, timeout: 60);
    }

    /** Serves the application, one request after another. Returns its address. */
    public function serve(): string
    {
        $address = '127.0.0.1:'.Port::free();
        // The script that "php artisan serve" uses too. Testbench reads the environment only in $_ENV here.
        $this->processes->start(new Process([PHP_BINARY, '-d', 'variables_order=EGPCS', '-S', $address, 'server.php'], self::ROOT, $this->environment));
        $this->processes->waitUntil(static fn (): bool => Port::isOpen($address));

        return "http://$address";
    }

    /**
     * Serves the application with PHP-FPM, whose worker is replaced after some requests.
     *
     * @param  array<string, string>  $environment
     */
    public function serveWithFpm(int $requests = 1000, string $root = self::ROOT, array $environment = []): Fpm
    {
        $fpm = new Fpm($root, $this->directory, [...$this->environment, ...$environment]);
        $this->processes->start($fpm->process($requests));
        $this->processes->waitUntil($fpm->isReady(...));

        return $fpm;
    }

    /** Stops Veille during these calls, then starts it again. */
    public function withoutVeille(Closure $callback): void
    {
        $this->veille->stop();
        $callback();
        $this->veille = new Listener("$this->directory/events.sock");
    }

    public function get(string $url, float $timeout = 20): string
    {
        $body = (string) new Client()->get($url, ['timeout' => $timeout, 'http_errors' => false])->getBody();
        // Like the real one, Veille does not let its connections fill up.
        $this->veille->bytes();

        return $body;
    }

    /**
     * Waits until Veille has received this.
     *
     * @param  Closure(Frames): bool  $condition
     */
    public function received(Closure $condition, float $seconds = 20): Frames
    {
        $frames = new Frames;
        $this->processes->waitUntil(function () use ($condition, &$frames): bool {
            try {
                $frames = $this->veille->frames();
            } catch (InsufficientDataException) {
                return false; // The end of a frame is on its way.
            }

            return $condition($frames);
        }, $seconds);

        return $frames;
    }

    /** What was received, once nothing more comes. */
    public function settle(int $milliseconds = 400): Frames
    {
        do {
            $before = strlen($this->veille->bytes());
            Sleep::for($milliseconds)->milliseconds();
        } while (strlen($this->veille->bytes()) !== $before);

        return $this->veille->frames();
    }

    public function stop(): void
    {
        $this->processes->stop();
        $this->veille->stop();
        new Filesystem()->deleteDirectory($this->directory);
    }
}
