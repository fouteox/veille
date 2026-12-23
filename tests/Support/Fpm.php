<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use hollodotme\FastCGI\Client;
use hollodotme\FastCGI\Interfaces\ProvidesResponseData;
use hollodotme\FastCGI\Requests\GetRequest;
use hollodotme\FastCGI\SocketConnections\UnixDomainSocket;
use Symfony\Component\Process\ExecutableFinder;
use Symfony\Component\Process\Process;

/** A PHP-FPM pool of a single worker, so that two requests always meet the same process. */
final readonly class Fpm
{
    /** @param array<string, string> $environment */
    public function __construct(private string $root, private string $directory, private array $environment) {}

    /** The binary of this version of PHP. */
    public static function binary(): ?string
    {
        $finder = new ExecutableFinder;
        $folders = ['/usr/sbin', '/usr/local/sbin'];

        return $finder->find('php-fpm'.PHP_MAJOR_VERSION.'.'.PHP_MINOR_VERSION, extraDirs: $folders) ?? $finder->find('php-fpm', extraDirs: $folders);
    }

    /** @param int $requests after which the worker leaves its place to a new one */
    public function process(int $requests): Process
    {
        $environment = '';
        foreach ($this->environment as $name => $value) {
            $environment .= "env[$name] = \"$value\"\n";
        }
        file_put_contents("$this->directory/fpm.conf", <<<INI
            [global]
            error_log = $this->directory/fpm.log
            [test]
            listen = $this->directory/fpm.sock
            pm = static
            pm.max_children = 1
            pm.max_requests = $requests
            $environment
            INI);
        $command = [(string) self::binary(), '-F', '-y', "$this->directory/fpm.conf"];
        if (posix_geteuid() === 0) {
            // PHP-FPM refuses to run as root.
            new Process(['chmod', '-R', 'a+rwX', $this->directory])->mustRun();
            $command = ['setpriv', '--reuid=1000', '--regid=1000', '--clear-groups', ...$command];
        }

        return new Process($command);
    }

    public function isReady(): bool
    {
        return file_exists("$this->directory/fpm.sock");
    }

    /** @param array<string, string> $variables of the FastCGI request */
    public function get(string $uri, array $variables = []): ProvidesResponseData
    {
        $request = new GetRequest((string) realpath("$this->root/public/index.php"));
        $request->setRequestUri($uri);
        $request->addCustomVars(['SCRIPT_NAME' => '/index.php', 'QUERY_STRING' => (string) parse_url($uri, PHP_URL_QUERY), ...$variables]);

        return new Client()->sendRequest(new UnixDomainSocket("$this->directory/fpm.sock", 5000, 20_000), $request);
    }
}
