<?php

declare(strict_types=1);

use Symfony\Component\Process\Process;
use Veille\Transport;

it('connects to Veille', function () {
    [$code, $output] = $this->command('veille:check');

    $uid = posix_geteuid();
    $name = posix_getpwuid($uid)['name'] ?? '';
    expect($code)->toBe(0)
        ->and($output)->toContain("Account $name (UID $uid): connected to Veille, or to its relay.")
        ->and(str_contains($output, 'root ignores permissions'))->toBe($uid === 0);
});

it('says that it checks the relay, not the server behind it', function () {
    config(['veille.settings.VEILLE_SERVER' => '10.0.0.5']);

    [$code, $output] = $this->command('veille:check');

    expect($code)->toBe(0)
        ->and($output)->toContain('connected to the relay')
        ->and($output)->toContain('10.0.0.5');
    // Laravel reads "VEILLE_SERVER=" as an empty text.
    config(['veille.settings.VEILLE_SERVER' => '']);
    expect($this->command('veille:check')[1])->toContain('connected to Veille');
});

it('says what stands between the application and Veille', function (Closure $prepare, string $explanation) {
    config(['veille.socket' => $prepare($this->directory)]);

    [$code, $output] = $this->command('veille:check');

    expect($code)->toBe(1)
        ->and($output)->toContain($explanation);
})->with([
    'the tests of an application' => [fn () => null, 'APP_ENV is "testing"'],
    'empty' => [fn () => '', 'then run php artisan config:clear'],
    'relative' => [fn () => 'events.sock', 'VEILLE_SOCKET must be an absolute path'],
    'too long' => [fn () => '/'.str_repeat('a', Transport::MAX_PATH_BYTES), 'longer than '.Transport::MAX_PATH_BYTES.' bytes.'],
    'no folder' => [fn (string $folder) => "$folder/missing/events.sock", 'missing does not exist. Run php artisan veille or'],
    'not started' => [fn (string $folder) => "$folder/other.sock", 'other.sock does not exist. Veille has not started'],
    'stopped' => [function (string $folder): string {
        // A file remains after a brutal stop.
        new Process([PHP_BINARY, '-r', 'stream_socket_server("unix://$argv[1]");', "$folder/dead.sock"])->mustRun();

        return "$folder/dead.sock";
    }, 'dead.sock: Connection refused'],
]);

it('says what is closed to this account', function (string $path, string $closed) {
    mkdir("$this->directory/closed", 0600);
    chmod("$this->directory/events.sock", 0400);
    config(['veille.socket' => "$this->directory/$path"]);

    [$code, $output] = $this->command('veille:check');

    expect($code)->toBe(1)
        ->and($output)->toContain("$this->directory/$closed is closed to this account");
})->with([
    'a folder' => ['closed/veille/events.sock', 'closed'],
    'the socket' => ['events.sock', 'events.sock'],
])->skip(fn (): bool => posix_geteuid() === 0, 'root ignores permissions');
