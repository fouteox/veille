<?php

declare(strict_types=1);

use GuzzleHttp\Client;
use GuzzleHttp\Cookie\CookieJar;
use Illuminate\Support\Collection;
use Veille\Tests\Support\Application;
use Veille\Tests\Support\Processes;

// An application, the package and a new Veille, started apart: VEILLE_URL is the address that it prints, with its
// password, and VEILLE_SOCKET its socket. The tests of the dashboard may then look at the same traffic.

const TRAFFIC = ['orders' => 12, 'products' => 8, 'customers' => 6, 'invoices' => 4, 'payments' => 3, 'inventory' => 2, 'reports' => 1];

/** @return Collection<array-key, array<string, mixed>> */
function read(string $path): Collection
{
    $response = new Client()->get(getenv('VEILLE_URL')."api/$path");
    $body = (string) $response->getBody();
    // Neither in a text, nor in an address.
    expect($body)->not->toContain(CANARY);
    /** @var array<array-key, array<string, mixed>> $rows */
    $rows = json_decode($body, true, flags: JSON_THROW_ON_ERROR);

    return new Collection($rows);
}

beforeAll(function () {
    $application = new Application(['VEILLE_SOCKET' => (string) getenv('VEILLE_SOCKET')]);
    try {
        $url = $application->serve();
        $client = new Client([
            'base_uri' => $url,
            'http_errors' => false,
            'headers' => ['Authorization' => 'Bearer '.CANARY, 'Accept' => 'application/json'],
            'cookies' => CookieJar::fromArray(['session' => CANARY], '127.0.0.1'),
        ]);
        foreach (TRAFFIC as $name => $count) {
            for ($i = 0; $i < $count; $i++) {
                $client->get("/$name/".CANARY.'?token='.CANARY);
            }
        }
        $application->processes->waitUntil(fn (): bool => read('routes')->sum('hits') === array_sum(TRAFFIC));
    } finally {
        $application->stop();
    }
});

it('counts every request, job, query and error once', function () {
    $traffic = Collection::make(TRAFFIC)->mapWithKeys(fn (int $count, string $name): array => ["GET /$name/{id}" => $count]);

    expect(read('routes')->pluck('hits', 'label')->all())->toEqual($traffic->all())
        ->and(read('routes')->sum('failures'))->toBe(5)
        ->and(read('jobs')->where('kind', 'job')->pluck('hits', 'label')->all())->toBe(['Workbench\App\Jobs\ConfirmOrder' => 12])
        ->and(read('queries')->sum('hits'))->toBe(array_sum(TRAFFIC) + 12)
        ->and(read('losses'))->toBeEmpty();
});

it('draws the same requests for every period', function (string $period) {
    $chart = read("charts/routes?period=$period")->all();
    $total = fn (int $column): mixed => Collection::wrap(data_get($chart, "points.*.$column"))->sum();

    expect([$total(1), $total(2)])->toBe([array_sum(TRAFFIC), 5]);
})->with(['1h', '24h', '7d', '30d']);

it('turns the errors into issues, without what they contained', function () {
    $errors = fn (): Collection => Collection::wrap(read('issues')->get('issues'))->where('type', 'exception');
    // Veille looks for them every ten seconds.
    new Processes()->waitUntil(fn (): bool => $errors()->count() === 2);

    expect($errors()->pluck('message', 'exception_class')->sortKeys()->all())->toBe([
        'LogicException' => 'Order unavailable: token=?',
        'RuntimeException' => 'Payment failed: password=?',
    ]);
});

it('gathers a request, its job and their queries in one trace', function () {
    $trace = read('routes')->where('label', 'GET /orders/{id}')->implode('trace_id');

    expect(read("traces/$trace")->pluck('kind')->sort()->values()->all())->toBe(['job', 'query', 'query', 'request']);
});
