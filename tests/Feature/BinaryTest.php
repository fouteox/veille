<?php

declare(strict_types=1);

use Illuminate\Http\Client\Request;
use Illuminate\Support\Facades\File;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Sleep;
use Psr\Http\Message\RequestInterface;
use Veille\Installation\Binary;
use Veille\Installation\Installation;
use Veille\Laravel\DownloadClient;
use Veille\Tests\Support\Protocol;

const RELEASE = 'https://github.com/fouteox/veille/releases/download/v'.Binary::VERSION;
const CONTENT = "#!/bin/sh\necho veille\n";

beforeEach(function () {
    config(['veille.socket' => null, 'veille.binary' => null]);
    $this->installation = app(Installation::class);
    $this->installation->prepare();
    $this->client = new DownloadClient;
    app()->instance(DownloadClient::class, $this->client);
    $this->announced = [];
    $this->path = fn (): string => app(Binary::class)->path(function (string $message): void {
        $this->announced[] = $message;
    });
});

/** Takes the place of the release on GitHub. */
function publish(string $content, string $checksum): void
{
    app(DownloadClient::class)->fake(function (Request $request) use ($content, $checksum) {
        $files = array_map(fn (string $name): string => "$checksum  $name", ['veille-linux-x86_64', 'veille-linux-arm64', 'veille-macos-arm64']);

        return Http::response(str_ends_with($request->url(), '/SHA256SUMS') ? implode("\n", $files)."\n" : $content);
    });
}

it('downloads the binary once, checks it, and removes the previous version', function () {
    publish(CONTENT, hash('sha256', CONTENT));
    File::put($this->installation->directory.'/veille-0.0.0', 'the previous version');

    $path = ($this->path)();

    expect(($this->path)())->toBe($path)
        // A new version of the package must not run the previous binary.
        ->and($path)->toEndWith('/veille-'.Binary::VERSION)
        ->and($this->announced)->toHaveCount(1)
        ->and(File::get($path))->toBe(CONTENT)
        ->and(fileperms($path) & 0777)->toBe(0755)
        ->and(File::glob($this->installation->directory.'/*'))->toBe([$path]);
    $this->client->assertSentCount(2);
    $this->client->assertSent(fn (Request $request): bool => $request->url() === RELEASE.'/SHA256SUMS');
    $this->client->assertSent(fn (Request $request): bool => str_starts_with($request->url(), RELEASE.'/veille-'));
});

it('checks the certificate and sends no token, whatever the application does for its own calls', function (mixed $verify, mixed $used) {
    Http::globalOptions(['verify' => $verify, 'proxy' => 'http://proxy.test', 'headers' => ['Authorization' => 'Bearer token']]);
    Http::globalRequestMiddleware(fn (RequestInterface $request): RequestInterface => $request->withHeader('Authorization', 'Bearer token'));
    $asked = [];
    $this->client->fake(function (Request $request, array $options) use (&$asked) {
        $asked[] = [$options['verify'] ?? true, $options['proxy'], $request->hasHeader('Authorization')];

        return Http::response(hash('sha256', CONTENT));
    });

    expect($this->path)->toThrow(RuntimeException::class)
        ->and($asked)->toBe([[$used, 'http://proxy.test', false]]);
})->with([[false, true], ['/etc/ssl/company.pem', '/etc/ssl/company.pem']]);

it('keeps nothing of a binary that does not match its checksum', function () {
    publish('something else', hash('sha256', CONTENT));

    expect($this->path)->toThrow(RuntimeException::class, 'does not match its checksum')
        ->and(File::glob($this->installation->directory.'/*'))->toBe([])
        // A failed start does not take the application away from a shared Veille.
        ->and($this->installation->socket())->toBe(Protocol::read()->defaultSocket);
});

it('leaves no part of a binary that it cannot write, and keeps the previous version', function () {
    publish(CONTENT, hash('sha256', CONTENT));
    $previous = $this->installation->directory.'/veille-0.0.0';
    File::put($previous, 'the previous version');
    // Nothing takes the name of a folder that is not empty: like a full disk, it stops the installation half-way.
    $folder = $this->installation->directory.'/veille-'.Binary::VERSION;
    File::ensureDirectoryExists("$folder/file");

    expect($this->path)->toThrow(RuntimeException::class, 'cannot be written: rename')
        ->and(File::glob($this->installation->directory.'/*'))->toBe([$previous, $folder]);
});

it('leaves the temporary file of another process that downloads the same version', function () {
    publish(CONTENT, hash('sha256', CONTENT));
    touch($other = $this->installation->directory.'/veille-'.Binary::VERSION.'a1B2c3');

    ($this->path)();

    expect($other)->toBeFile();
});

it('refuses a release without the checksum of this binary', function () {
    $this->client->fake(['*' => Http::response(hash('sha256', CONTENT)."  another-file\n")]);

    expect($this->path)->toThrow(RuntimeException::class, 'is missing from the SHA256SUMS file');
    $this->client->assertSentCount(1);
});

it('says which address refuses the download three times, without its page', function () {
    Sleep::fake();
    $this->client->fake(['*' => Http::response('<!DOCTYPE html>', 404)]);

    expect($this->path)->toThrow(new RuntimeException(RELEASE.'/SHA256SUMS: HTTP status 404.'));
    $this->client->assertSentCount(3);
});

it('uses the binary of the settings, without downloading anything', function () {
    $this->client->fake();
    config(['veille.binary' => '/usr/local/bin/veille']);

    expect(($this->path)())->toBe('/usr/local/bin/veille')
        ->and($this->announced)->toBe([])
        ->and(app(Binary::class)->isAvailable())->toBeTrue();
    $this->client->assertNothingSent();
});

it('sends to the Veille of the application once it has started', function () {
    File::put($this->installation->pidFile(), '1');

    expect($this->installation->socket())->toBe($this->installation->localSocket());
});
