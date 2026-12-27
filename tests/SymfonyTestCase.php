<?php

declare(strict_types=1);

namespace Veille\Tests;

use Closure;
use Override;
use PHPUnit\Framework\TestCase;
use Symfony\Bundle\FrameworkBundle\Console\Application;
use Symfony\Component\Console\Input\StringInput;
use Symfony\Component\Console\Output\BufferedOutput;
use Symfony\Component\EventDispatcher\EventDispatcherInterface;
use Symfony\Component\Filesystem\Filesystem;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Veille\Symfony\Recorders\SafeTracker;
use Veille\Tests\Support\Directory;
use Veille\Tests\Support\Frames;
use Veille\Tests\Support\Listener;
use Veille\Tests\Support\SymfonyApplication;
use Veille\Tests\Support\SymfonyKernel;

/** A Symfony application in the process of the test, that sends to a Veille held by the test. */
abstract class SymfonyTestCase extends TestCase
{
    /** The folder of the application. All the tests share it, with its compiled container. */
    private static string $root;

    public private(set) string $directory;

    public private(set) Listener $veille;

    public private(set) SymfonyKernel $kernel;

    #[Override]
    public static function setUpBeforeClass(): void
    {
        self::$root ??= self::temporary();
    }

    #[Override]
    protected function setUp(): void
    {
        $this->directory = Directory::temporary();
        $this->veille = new Listener("$this->directory/events.sock");
        $this->start(['APP_SECRET' => 'secret', 'VEILLE_SOCKET' => "$this->directory/events.sock"]);
    }

    #[Override]
    protected function tearDown(): void
    {
        $this->kernel->shutdown();
        $this->veille->stop();
        foreach (array_keys($_SERVER) as $name) {
            if ($name === 'APP_SECRET' || str_starts_with((string) $name, 'VEILLE_')) {
                unset($_SERVER[$name]);
            }
        }
        new Filesystem()->remove([$this->directory, self::$root.'/var/share']);
    }

    /**
     * Starts the application again, with these settings too.
     *
     * @param  array<string, string>  $settings
     */
    public function start(array $settings = [], string $environment = 'prod'): void
    {
        foreach ($settings as $name => $value) {
            $_SERVER[$name] = $value;
        }
        $this->kernel = new SymfonyKernel(self::$root, $environment);
        $handlers = [get_error_handler(), get_exception_handler()];
        $this->kernel->boot();
        // Symfony expects to leave with its process.
        while (get_error_handler() !== $handlers[0]) {
            restore_error_handler();
        }
        while (get_exception_handler() !== $handlers[1]) {
            restore_exception_handler();
        }
    }

    public function application(): SymfonyApplication
    {
        return $this->service(SymfonyApplication::class);
    }

    /**
     * @template T of object
     *
     * @param  class-string<T>  $class
     * @param  ?string  $id  its class by default
     * @return T
     */
    public function service(string $class, ?string $id = null): object
    {
        $service = $this->kernel->getContainer()->get($id ?? $class);

        return $service instanceof $class ? $service : self::fail("No $class");
    }

    /** @param int $priority as in the application: the higher it is, the sooner it is called */
    public function listen(string $event, Closure $listener, int $priority = 0): void
    {
        $this->service(EventDispatcherInterface::class, 'event_dispatcher')->addListener($event, $listener, $priority);
    }

    public function tracker(): SafeTracker
    {
        return $this->service(SafeTracker::class, 'test.tracker');
    }

    /**
     * A request, until the end of what follows its response.
     *
     * @param  array<string, string>  $server
     * @param  array<string, ?string>  $cookies
     */
    public function visit(string $uri, string $method = 'GET', array $server = [], array $cookies = []): Response
    {
        $request = Request::create($uri, $method, cookies: $cookies, server: $server);
        $response = $this->kernel->handle($request);
        $this->kernel->terminate($request, $response);

        return $response;
    }

    /** @return array{int, string} exit code and output of a console command, on a single line */
    public function command(string $command): array
    {
        $application = new Application($this->kernel);
        $application->setAutoExit(false);
        $output = new BufferedOutput;
        $code = $application->run(new StringInput($command), $output);

        return [$code, trim((string) preg_replace('~\s+~', ' ', $output->fetch()))];
    }

    public function frames(): Frames
    {
        return $this->veille->frames();
    }

    /** Removed at the end of the process. */
    private static function temporary(): string
    {
        $directory = Directory::temporary();
        new Filesystem()->mirror(__DIR__.'/Fixtures/symfony', $directory);
        register_shutdown_function(static fn () => new Filesystem()->remove($directory));

        return $directory;
    }
}
