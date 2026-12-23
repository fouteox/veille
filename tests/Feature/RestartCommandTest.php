<?php

declare(strict_types=1);

use Illuminate\Support\Facades\File;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Sleep;
use Symfony\Component\Process\Exception\ProcessSignaledException;
use Symfony\Component\Process\Process;

beforeEach(function () {
    config(['veille.socket' => null, 'veille.binary' => '/bin/true']);
    mkdir(storage_path('veille'), recursive: true);
    $this->pidFile = storage_path('veille/events.sock.pid');
});

function runningVeille(string $pidFile): Process
{
    // Like the binary, it holds a lock on its file.
    $code = '$file = fopen($argv[1], "w"); flock($file, LOCK_EX); fwrite($file, getmypid()); echo "ready"; sleep(30);';
    $veille = new Process([PHP_BINARY, '-r', $code, $pidFile]);
    $veille->start();
    $veille->waitUntil(fn (string $type, string $output): bool => str_contains($output, 'ready'));

    return $veille;
}

it('stops the Veille of this application', function () {
    $veille = runningVeille($this->pidFile);

    [$code, $output] = $this->command('veille:restart');

    expect($code)->toBe(0)
        ->and($output)->toContain('Veille is stopping');

    expect(fn (): int => $veille->wait())->toThrow(ProcessSignaledException::class)
        ->and($veille->getTermSignal())->toBe(SIGTERM);
});

it('keeps the version that runs when the new one cannot be downloaded', function () {
    config(['veille.binary' => null]);
    Sleep::fake();
    Http::fake(['*' => Http::response(status: 404)]);
    $veille = runningVeille($this->pidFile);

    [$code, $output] = $this->command('veille:restart');

    expect($code)->toBe(1)
        ->and($output)->toContain('Veille was not stopped')
        ->and($output)->toContain('HTTP status 404')
        ->and($veille->isRunning())->toBeTrue();
    $veille->stop();
});

it('names the account that runs Veille', function (string $path, string $foreign) {
    File::deleteDirectory(storage_path($path));
    symlink($foreign, storage_path($path));

    [$code, $output] = $this->command('veille:restart');

    expect($code)->toBe(1)
        ->and($output)->toContain('belongs to the root account');
})->with([
    'the folder' => ['veille', '/usr'],
    // Started once with sudo, in the folder of this account.
    'the data' => ['veille/data', '/usr'],
    'the lock' => ['veille/events.sock.pid', '/etc/passwd'],
])->skip(fn (): bool => posix_geteuid() === 0, 'root ignores permissions');

it('leaves a process that took the number of a stopped Veille', function () {
    $other = new Process(['sleep', '30']);
    $other->start();
    file_put_contents($this->pidFile, (string) $other->getPid());

    [$code, $output] = $this->command('veille:restart');

    expect($code)->toBe(0)
        ->and($output)->toContain('has not started Veille');

    expect($other->isRunning())->toBeTrue();
    $other->stop();
});

it('has nothing to stop when Veille never started here', function () {
    // Closed or not, this folder does not belong to another account.
    chmod(storage_path('veille'), 0500);

    [$code, $output] = $this->command('veille:restart');

    expect($code)->toBe(0)
        ->and($output)->toContain('has not started Veille');
});
