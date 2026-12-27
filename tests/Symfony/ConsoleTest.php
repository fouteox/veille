<?php

declare(strict_types=1);

use Symfony\Component\Process\Process;

it('connects to Veille', function () {
    [$code, $output] = $this->command('veille:check');

    expect($code)->toBe(0)
        ->and($output)->toContain('connected to Veille, or to its relay.')
        ->and(str_contains($output, 'root ignores permissions'))->toBe(posix_geteuid() === 0);
});

it('says why nothing is recorded', function (string $environment, ?string $socket, string $explanation) {
    unset($_SERVER['VEILLE_SOCKET']);
    $this->start($socket === null ? [] : ['VEILLE_SOCKET' => $socket], $environment);

    $this->visit('/orders/42');
    [$code, $output] = $this->command('veille:check');

    expect($code)->toBe(1)
        ->and($output)->toContain($explanation)
        ->and($this->frames()->entries())->toBeEmpty();
})->with([
    'the tests of an application' => ['test', null, 'APP_ENV is "test"'],
    'empty' => ['prod', '', 'Remove this line from .env.local'],
    'not started' => ['prod', '/tmp/no-veille/events.sock', 'Run php bin/console veille or'],
]);

it('gives the binary its settings and the folder that deployments share, nothing else', function (string $command, string $arguments) {
    // It prints what it receives.
    $binary = "$this->directory/veille";
    file_put_contents($binary, "#!/bin/sh\necho \"[$*]\"\nenv\n");
    chmod($binary, 0755);
    $process = new Process([PHP_BINARY, __DIR__.'/../Fixtures/symfony/console.php', ...explode(' ', $command)], env: [
        'VEILLE_BINARY' => $binary,
        'VEILLE_PASSWORD' => 'secret',
        'VEILLE_LISTEN' => '',
        'APP_SECRET' => CANARY,
        'TEST_DIRECTORY' => $this->directory,
    ]);

    expect($process->mustRun()->getOutput())->toContain("[$arguments]")
        ->toContain('VEILLE_PASSWORD=secret')
        ->toContain("VEILLE_DATA=$this->directory/var/share/veille/data")
        ->not->toContain('VEILLE_LISTEN')
        ->not->toContain(CANARY);
})->with([
    ['veille', ''],
    ['veille:url', 'url'],
    ['veille:test-alerts', 'test-alerts'],
    ['veille:relay-env 10.0.0.5', 'relay-env 10.0.0.5'],
    ['veille:mcp', 'mcp'],
    ['veille:mcp --revoke', 'mcp --revoke'],
]);

it('says why the binary does not start', function () {
    $this->start(['VEILLE_BINARY' => '/no/such/veille']);

    [$code, $output] = $this->command('veille:url');

    expect($code)->toBe(1)
        ->and($output)->toContain('/no/such/veille: No such file or directory');
});

it('has nothing to stop when Veille never started here', function () {
    expect($this->command('veille:restart'))->toBe([0, '[INFO] No Veille of this application is running.']);
});
