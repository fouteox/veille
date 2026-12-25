<?php

declare(strict_types=1);

use Illuminate\Support\Facades\File;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Sleep;
use phpmock\Mock;
use Symfony\Component\Process\Exception\ProcessSignaledException;
use Symfony\Component\Process\Process;
use Veille\Installation\DownloadClient;

// The extension may be missing. PHP remembers the first function it finds: this one must exist before.
$missing = new Mock('Veille\Console', 'posix_kill', static fn () => throw new Error('Call to undefined function posix_kill()'));
$missing->define();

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
    app()->instance(DownloadClient::class, new DownloadClient);
    app(DownloadClient::class)->fake(['*' => Http::response(status: 404)]);
    $veille = runningVeille($this->pidFile);

    [$code, $output] = $this->command('veille:restart');

    expect($code)->toBe(1)
        ->and($output)->toContain('Veille was not stopped')
        ->and($output)->toContain('HTTP status 404')
        ->and($veille->isRunning())->toBeTrue();
    $veille->stop();
});

it('says why the system does not stop Veille', function () use ($missing) {
    $missing->enable();
    $veille = runningVeille($this->pidFile);

    [$code, $output] = $this->command('veille:restart');
    $missing->disable();
    $veille->stop();

    expect($code)->toBe(1)
        ->and($output)->toContain('Veille was not stopped')
        ->and($output)->toContain('posix_kill');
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
        ->and($output)->toContain('No Veille of this application is running');

    expect($other->isRunning())->toBeTrue();
    $other->stop();
});

it('has nothing to stop when Veille never started here', function () {
    // Closed or not, this folder does not belong to another account.
    chmod(storage_path('veille'), 0500);

    [$code, $output] = $this->command('veille:restart');

    expect($code)->toBe(0)
        ->and($output)->toContain('No Veille of this application is running');
});

it('accepts the folder of another account that lets this one write', function () {
    File::deleteDirectory(storage_path('veille'));
    symlink('/tmp', storage_path('veille'));

    expect($this->command('veille:restart')[1])->toContain('No Veille of this application is running');
})->skip(fn (): bool => posix_geteuid() === 0, 'this folder is that of root');

it('stops nothing when the lock is taken by a Veille without a usable number', function (string $content, int $expected, string $explanation) {
    $lock = new SplFileObject($this->pidFile, 'w');
    $lock->flock(LOCK_EX);
    $lock->fwrite($content);

    [$code, $output] = $this->command('veille:restart');

    expect($code)->toBe($expected)
        ->and($output)->toContain($explanation);
})->with([
    // It starts. Zero would stop all the processes of the group.
    'not written yet' => ['', 0, 'No Veille of this application is running'],
    'refused by the system' => ['999999999', 1, 'Process 999999999: No such process'],
]);
