<?php

declare(strict_types=1);

use Illuminate\Filesystem\Filesystem;
use Veille\Tests\Support\Application;
use Veille\Tests\Support\Directory;

// The commands that leave their process to the binary. Two programs of the system take its place.

it('gives the binary its own settings, and none of the secrets of the application', function () {
    $application = new Application([
        'VEILLE_BINARY' => '/usr/bin/env',
        'VEILLE_PASSWORD' => 'a password',
        'VEILLE_RETENTION_DAYS' => '',
        'DB_PASSWORD' => CANARY,
    ]);
    $folder = $application->directory.'/storage/veille';

    $output = $application->artisan('veille')->mustRun()->getOutput();

    $mode = fileperms($folder) & 0777;
    $isIgnored = is_file("$folder/.gitignore");
    $application->stop();

    expect(explode("\n", trim($output)))->toBe(["VEILLE_SOCKET=$folder/events.sock", "VEILLE_DATA=$folder/data", 'VEILLE_PASSWORD=a password'])
        ->and($mode)->toBe(0711)
        ->and($isIgnored)->toBeTrue();
});

it('keeps the password out of Git, even in a folder that was already there', function () {
    $application = new Application(['VEILLE_BINARY' => '/usr/bin/true']);
    $folder = $application->directory.'/storage/veille';
    (new Filesystem)->ensureDirectoryExists($folder);

    $application->artisan('veille')->mustRun();
    $content = @file_get_contents("$folder/.gitignore");
    $application->stop();

    expect($content)->toBe("*\n");
});

it('calls the binary with these arguments', function (string $command, string $arguments) {
    $application = new Application(['VEILLE_BINARY' => '/bin/echo']);

    $output = $application->artisan(...explode(' ', $command))->mustRun()->getOutput();
    $application->stop();

    expect($output)->toBe("$arguments\n");
})->with([
    ['veille', ''],
    ['veille:url', 'url'],
    ['veille:test-alerts', 'test-alerts'],
    ['veille:relay-env monitoring.example.test', 'relay-env monitoring.example.test'],
    ['veille:mcp', 'mcp'],
    ['veille:mcp --revoke', 'mcp --revoke'],
]);

it('says why the binary does not start', function () {
    $application = new Application(['VEILLE_BINARY' => '/missing/veille']);
    $process = $application->artisan('veille');
    $process->run();
    $application->stop();

    expect($process->getExitCode())->toBe(1)
        ->and($process->getOutput())->toContain('/missing/veille: No such file or directory');
});

it('advises Docker without the extension that starts the binary', function () {
    $settings = Directory::temporary();
    file_put_contents("$settings/without-pcntl.ini", 'disable_functions = pcntl_exec');
    $application = new Application(['PHP_INI_SCAN_DIR' => ":$settings"]);
    $process = $application->artisan('veille');
    $process->run();
    $application->stop();
    new Filesystem()->deleteDirectory($settings);

    expect($process->getExitCode())->toBe(1)
        ->and($process->getOutput())->toContain('Without it, run Veille with Docker.');
});

it('names the account that runs Veille', function () {
    $application = new Application(['VEILLE_BINARY' => '/bin/echo']);
    symlink('/usr', "$application->directory/storage/veille");
    $process = $application->artisan('veille:url');
    $process->run();
    $application->stop();

    expect($process->getExitCode())->toBe(1)
        ->and($process->getOutput())->toContain('belongs to the root account');
})->skip(fn (): bool => posix_geteuid() === 0, 'root ignores permissions');
