<?php

declare(strict_types=1);

use Veille\Tests\Support\Application;
use Veille\Tests\Support\Fpm;
use Veille\Tests\Support\Frame;
use Veille\Tests\Support\Listener;

beforeEach(function () {
    $this->application = new Application(['VEILLE_FPM_PERSISTENT' => 'true']);
})->skip(fn (): bool => Fpm::binary() === null, 'PHP-FPM is not installed');

afterEach(fn () => $this->application->stop());

it('sends each request of a worker, and nothing of its content', function () {
    $fpm = $this->application->serveWithFpm();
    foreach (range(1, 3) as $_) {
        $response = $fpm->get('/?password='.CANARY, ['HTTP_COOKIE' => 'session='.CANARY, 'HTTP_AUTHORIZATION' => 'Bearer '.CANARY]);
        expect($response->getBody())->toBe('ok');
    }

    $entries = $this->application->settle()->entries();
    $bytes = $this->application->veille->bytes();

    expect($entries->rows('label', 'status', 'server', 'release'))->toBe(array_fill(0, 3, ['GET /', 200, 'test-1', 'v7']))
        ->and($entries->unique(fn (Frame $entry): string => $entry->id('trace_id')))->toHaveCount(3)
        ->and($entries->every(fn (Frame $entry): bool => $entry->int('duration_us') > 0))->toBeTrue()
        ->and($bytes)->not->toContain(CANARY)->not->toContain('Bearer');
});

it('keeps its connection between two requests, until the worker is replaced', function () {
    $fpm = $this->application->serveWithFpm(requests: 3);
    $veille = $this->application->veille;

    foreach ([1, 0, 0] as $newConnections) {
        $fpm->get('/');
        usleep(100_000);
        expect($veille->accept())->toBe($newConnections)
            ->and($veille->read())->not->toBe('');
    }
    expect($veille->isClosed())->toBeTrue();

    $fpm->get('/');
    usleep(100_000);
    expect($veille->accept())->toBe(1)
        ->and($veille->read())->not->toBe('');
});

// In a stream that another application has opened, a request without a name would pass for one of that application.
it('opens a connection for each request', function (array $environment) {
    /** @var array<string, string> $environment */
    $application = new Application($environment);
    $fpm = $application->serveWithFpm();
    $seen = [];
    foreach (range(1, 2) as $_) {
        $fpm->get('/');
        usleep(100_000);
        $seen[] = [$application->veille->accept(), $application->veille->read() !== '', $application->veille->isClosed()];
    }
    $application->stop();

    expect($seen)->toBe([[1, true, true], [1, true, true]]);
})->with([
    'by default' => [[]],
    'refused in words' => [['VEILLE_FPM_PERSISTENT' => 'off']],
    'without a name' => [['VEILLE_FPM_PERSISTENT' => 'true', 'VEILLE_APP_NAME' => ' ']],
]);

// The stream outlives the request: the next one must not continue the send that was cut.
it('leaves the connection of a cut send', function () {
    $path = $this->application->directory.'/cut.sock';
    $veille = new Listener($path);
    $fpm = $this->application->serveWithFpm(root: __DIR__.'/../Fixtures/transport', environment: ['SOCKET' => $path]);

    expect($fpm->get('/?cut')->getBody())->toBe('false')
        ->and($veille->accept())->toBe(1)
        ->and($veille->read())->toStartWith('Shopxxx')
        ->and($fpm->get('/')->getBody())->toBe('true')
        ->and($veille->accept())->toBe(1)
        ->and($veille->read())->toBe('Shopnext')
        ->and($fpm->get('/')->getBody())->toBe('true')
        ->and($veille->accept())->toBe(0);
    $veille->stop();
});

it('answers while Veille is absent, counts the losses, then sends again', function () {
    $fpm = $this->application->serveWithFpm();
    $lost = $this->application->directory.'/events.sock.lost';
    $fpm->get('/');
    expect($this->application->settle()->entries())->toHaveCount(1);

    $this->application->withoutVeille(function () use ($fpm, $lost): void {
        foreach ([1, 2] as $losses) {
            expect($fpm->get('/')->getBody())->toBe('ok');
            usleep(100_000);
            clearstatcache();
            expect(filesize($lost))->toBe(4 * $losses);
        }
        unlink($lost);
    });
    usleep(100_000);
    $fpm->get('/');

    expect($this->application->settle()->entries()->rows('label'))->toBe([['GET /']])
        ->and($lost)->not->toBeFile();
});

// macOS takes an empty queue of connections for the largest one.
it('does not wait for a Veille that accepts nothing', function () {
    $fpm = $this->application->serveWithFpm();
    $path = $this->application->directory.'/events.sock';
    $this->application->withoutVeille(function () use ($fpm, $path): void {
        $full = new Listener($path, backlog: 0);
        // Even then, Linux lets one connection wait.
        $waiting = stream_socket_client("unix://$path");
        $startedAt = microtime(true);

        expect($fpm->get('/')->getBody())->toBe('ok')
            ->and(microtime(true) - $startedAt)->toBeLessThan(2.0);
        usleep(100_000);
        expect(filesize("$path.lost"))->toBe(4)
            ->and($waiting)->toBeResource()
            ->and($full->accept())->toBe(1);
        $full->stop();
    });
})->skipOnMac();
