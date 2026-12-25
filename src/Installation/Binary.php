<?php

declare(strict_types=1);

namespace Veille\Installation;

use Illuminate\Support\Facades\File;
use Illuminate\Support\Str;
use RuntimeException;
use Throwable;

/** The veille binary of this machine, in the version of this package. */
final readonly class Binary
{
    public const string VERSION = '0.4.0'; // x-release-please-version

    private const string RELEASES = 'https://github.com/fouteox/veille/releases/download';

    private const array PUBLISHED = ['veille-linux-x86_64', 'veille-linux-arm64', 'veille-macos-arm64'];

    public function __construct(private Installation $installation, private DownloadClient $client) {}

    /** Whether "php artisan veille" can start on this machine. */
    public static function isAvailable(): bool
    {
        return function_exists('pcntl_exec') && (self::configured() !== null || in_array(self::name(), self::PUBLISHED, true));
    }

    /**
     * Downloaded the first time.
     *
     * @param  callable(string): void  $announce  says that a download starts
     */
    public function path(callable $announce): string
    {
        $configured = self::configured();
        if ($configured !== null) {
            return $configured;
        }
        $path = $this->installation->directory.'/veille-'.self::VERSION;
        if (! File::isFile($path)) {
            $announce('Downloading Veille '.self::VERSION.' (about 14 MB).');
            $this->download(self::name(), $path);
        }

        return $path;
    }

    private static function configured(): ?string
    {
        $path = config('veille.binary');

        return is_string($path) && $path !== '' ? $path : null;
    }

    private static function name(): string
    {
        $system = PHP_OS_FAMILY === 'Darwin' ? 'macos' : strtolower(PHP_OS_FAMILY);
        $machine = php_uname('m');

        return "veille-$system-".($machine === 'aarch64' ? 'arm64' : $machine);
    }

    /** Checked before it gets its name: an incomplete or altered file never runs. */
    private function download(string $name, string $path): void
    {
        if (! in_array($name, self::PUBLISHED, true)) {
            throw new RuntimeException("No binary is published for this machine ($name). Compile one and set its path in VEILLE_BINARY.");
        }
        $release = self::RELEASES.'/v'.self::VERSION;
        $checksum = self::checksum($this->get("$release/SHA256SUMS"), $name);
        $binary = $this->get("$release/$name");
        if (hash('sha256', $binary) !== $checksum) {
            throw new RuntimeException("$release/$name does not match its checksum.");
        }
        try {
            File::replace($path, $binary, 0755);
        } catch (Throwable $error) {
            // Laravel leaves its temporary file, with at least six letters more, when the disk is full.
            File::delete(File::glob($path.'??????*'));
            throw $error;
        }
        // Not the temporary file of another process that downloads the same version.
        File::delete(array_filter(File::glob($this->installation->directory.'/veille-*'), static fn (mixed $old): bool => is_string($old) && ! str_starts_with($old, $path)));
    }

    private function get(string $url): string
    {
        $response = $this->client->createPendingRequest()->connectTimeout(10)->timeout(300)->retry(3, 1000, throw: false)->get($url);

        return $response->successful() ? $response->body() : throw new RuntimeException("$url: HTTP status {$response->status()}.");
    }

    /** @param string $list written by sha256sum: a checksum, then two spaces or " *", then a file name */
    private static function checksum(string $list, string $name): string
    {
        $checksum = Str::match('~^([0-9a-f]{64}) [ *]'.preg_quote($name, '~').'$~m', $list);

        return $checksum !== '' ? $checksum : throw new RuntimeException("$name is missing from the SHA256SUMS file of version ".self::VERSION.'.');
    }
}
