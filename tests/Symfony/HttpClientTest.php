<?php

declare(strict_types=1);

use Symfony\Component\HttpClient\CurlHttpClient;
use Symfony\Component\HttpClient\Exception\ClientException;
use Symfony\Component\HttpClient\Exception\TimeoutException;
use Symfony\Component\HttpClient\Exception\TransportException;
use Symfony\Component\HttpClient\Response\MockResponse;
use Symfony\Component\HttpClient\Response\StreamableInterface;
use Symfony\Component\HttpClient\Retry\GenericRetryStrategy;
use Symfony\Component\HttpClient\RetryableHttpClient;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Contracts\HttpClient\ChunkInterface;
use Symfony\Contracts\HttpClient\HttpClientInterface;
use Symfony\Contracts\HttpClient\ResponseInterface;
use Veille\Entries\Entry;
use Veille\Entries\EntryKind;
use Veille\Symfony\HttpClient\RecordedHttpClient;
use Veille\Tests\Support\RemoteService;
use Veille\Tests\Support\SymfonyApplication;

beforeEach(function () {
    $this->remote = $this->service(RemoteService::class);
});

it('sends the host and the status of each request, nothing else', function () {
    $this->application()->work = static function (SymfonyApplication $app): void {
        $app->http->request('GET', 'https://api.example.com/users/'.CANARY.'?key='.CANARY, ['auth_bearer' => CANARY])->getContent();
        $app->http->request('POST', 'http://127.0.0.1:9200/_search', ['json' => ['q' => CANARY]])->getStatusCode();
    };

    $this->visit('/orders/42');

    $frames = $this->frames();
    expect($frames->entries()->rows('http_count'))->toBe([[2]])
        ->and($frames->details(EntryKind::Http)->rows('label', 'status'))->toBe([['api.example.com', 200], ['127.0.0.1:9200', 200]])
        ->and($this->veille->bytes())->not->toContain(CANARY);
});

it('sends a request whose response the application only drops, or reads as it comes', function () {
    $this->application()->work = static function (SymfonyApplication $app): void {
        $app->http->request('GET', 'https://dropped.example.com');
        $response = $app->http->request('GET', 'https://streamed.example.com');
        foreach ($app->http->stream($response) as $chunk) {
            $chunk->getContent();
        }
    };

    $this->visit('/orders/42');

    expect($this->frames()->details(EntryKind::Http)->rows('label', 'status'))->toBe([['dropped.example.com', 200], ['streamed.example.com', 200]]);
});

it('sends an error of the other server, even when its exception outlives the request', function () {
    $this->remote->answer = static fn (): MockResponse => new MockResponse('no', ['http_code' => 422]);
    $this->application()->work = static fn (SymfonyApplication $app) => $app->http->request('GET', 'https://api.example.com')->toArray();

    expect($this->visit('/orders/42')->getStatusCode())->toBe(500);

    $frames = $this->frames();
    expect($frames->entries()->rows('exception_class'))->toBe([[ClientException::class]])
        ->and($frames->details(EntryKind::Http)->rows('status'))->toBe([[422]]);
});

it('gives the response of an error to the application that asks for it', function (Closure $read, mixed $expected) {
    $this->remote->answer = static fn (): MockResponse => new MockResponse('{"id":1}', ['http_code' => 404, 'response_headers' => ['x-id' => '1']]);
    $given = null;
    $this->application()->work = static function (SymfonyApplication $app) use ($read, &$given): void {
        $given = $read($app->http->request('GET', 'https://api.example.com'));
    };

    $this->visit('/orders/42');

    expect($given)->toBe($expected)
        ->and($this->frames()->details(EntryKind::Http)->rows('status'))->toBe([[404]]);
})->with([
    [static fn (ResponseInterface $response) => $response->getContent(false), '{"id":1}'],
    [static fn (ResponseInterface $response) => $response->toArray(false), ['id' => 1]],
    [static fn (ResponseInterface $response) => $response->getHeaders(false), ['x-id' => ['1']]],
]);

it('knows that the other server is late, whether the application then waits or not', function (bool $waits, int $status) {
    $server = stream_socket_server('tcp://127.0.0.1:0');
    assert($server !== false);
    $this->application()->work = function () use ($server, $waits): void {
        $http = new RecordedHttpClient(new CurlHttpClient, $this->tracker());
        $response = $http->request('GET', 'http://'.stream_socket_get_name($server, false), ['timeout' => 5]);
        foreach ($http->stream($response, 0.05) as $chunk) {
            expect($chunk->isTimeout())->toBeTrue();
            break;
        }
        if ($waits) {
            $client = stream_socket_accept($server, 5);
            assert($client !== false);
            fwrite($client, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
            expect($response->getContent())->toBe('ok');
        } else {
            $response->cancel();
        }
    };

    expect($this->visit('/orders/42')->getStatusCode())->toBe(200)
        ->and($this->frames()->details(EntryKind::Http)->rows('status'))->toBe([[$status]])
        // The time that it gives to stream(), not that of its request.
        ->and($this->frames()->entries()->sole()->int('duration_us'))->toBeLessThan(4_000_000);
})->with(['it leaves' => [false, Entry::NO_RESPONSE], 'it waits' => [true, 200]]);

it('sends a request without an answer, whose exception stays the same', function (Closure $response, string $class) {
    $this->remote->answer = $response;
    $this->application()->work = static function (SymfonyApplication $app): void {
        usleep(50_000);
        $app->http->request('GET', 'https://api.example.com')->getContent();
    };

    $this->visit('/orders/42');

    expect($this->frames()->entries()->rows('exception_class'))->toBe([[$class]])
        ->and($this->frames()->details(EntryKind::Http)->rows('status'))->toBe([[Entry::NO_RESPONSE]]);
    // From the request, not from the start of its entry.
    $entry = $this->frames()->entries()->sole();
    expect($entry->int('http_us'))->toBeLessThanOrEqual($entry->int('duration_us') - 50_000);
})->with([
    'refused' => [fn () => new MockResponse(info: ['error' => 'Connection refused']), TransportException::class],
    'too slow' => [fn () => new MockResponse((static function () {
        yield '';
        yield 'ok';
    })()), TimeoutException::class],
]);

it('leaves a request that the application cancels before its answer', function () {
    $this->remote->answer = static fn (): MockResponse => new MockResponse(info: ['http_code' => 0]);
    $this->application()->work = static fn (SymfonyApplication $app) => $app->http->request('GET', 'https://api.example.com')->cancel();

    $this->visit('/orders/42');

    expect($this->frames()->entries()->rows('status', 'http_count'))->toBe([[200, 0]]);
});

it('changes nothing out of an entry', function () {
    $this->start(['VEILLE_SOCKET' => '']);
    $this->application()->work = static function (SymfonyApplication $app): Response {
        $response = $app->http->request('GET', 'https://api.example.com');
        $chunks = $app->http->stream($response);

        return new Response(implode('', array_map(static fn (ChunkInterface $chunk): string => $chunk->getContent(), iterator_to_array($chunks, false))));
    };

    expect($this->visit('/orders/42')->getContent())->toBe('ok');
});

it('sends each try of a request that Symfony sends again after an error', function () {
    $this->remote->answer = function (): MockResponse {
        $this->remote->answer = null;

        return new MockResponse('', ['http_code' => 429]);
    };
    $this->application()->work = fn () => new Response($this->service(HttpClientInterface::class, 'test.retried')->request('GET', '/')->getContent());

    expect($this->visit('/orders/42')->getContent())->toBe('ok')
        ->and($this->frames()->details(EntryKind::Http)->rows('status'))->toBe([[429], [200]]);
});

it('sends each try of a request that nothing answers', function () {
    $this->application()->work = function (): void {
        $client = new RetryableHttpClient(new RecordedHttpClient(new CurlHttpClient, $this->tracker()), new GenericRetryStrategy(delayMs: 0), 2);
        // Nothing listens there.
        expect(static fn () => $client->request('GET', 'http://127.0.0.1:1')->getContent())->toThrow(TransportException::class);
    };

    $this->visit('/orders/42');

    expect($this->frames()->details(EntryKind::Http)->rows('status'))->toBe(array_fill(0, 3, [Entry::NO_RESPONSE]));
});

it('sends a request that fails while the application reads its response as it comes', function () {
    $this->remote->answer = static fn (): MockResponse => new MockResponse(info: ['error' => 'Connection refused']);
    $this->application()->work = static function (SymfonyApplication $app): void {
        foreach ($app->http->stream($app->http->request('GET', 'https://api.example.com')) as $chunk) {
            $chunk->getError();
        }
    };

    $this->visit('/orders/42');

    expect($this->frames()->details(EntryKind::Http)->rows('status'))->toBe([[Entry::NO_RESPONSE]]);
});

it('sends a request that is too slow for the application that reads its response as it comes', function () {
    $silent = stream_socket_server('tcp://127.0.0.1:0');
    assert($silent !== false);
    $this->application()->work = function () use ($silent): void {
        $client = new RecordedHttpClient(new CurlHttpClient, $this->tracker());
        foreach ($client->stream($client->request('GET', 'http://'.stream_socket_get_name($silent, false)), 0.01) as $chunk) {
            expect($chunk->isTimeout())->toBeTrue();
        }
    };

    // Otherwise, Symfony would hide that this expectation fails.
    expect($this->visit('/orders/42')->getStatusCode())->toBe(200)
        ->and($this->frames()->details(EntryKind::Http)->rows('status'))->toBe([[Entry::NO_RESPONSE]]);
});

it('sends the time until the answer, even when the application keeps the response', function (Closure $read) {
    $this->remote->answer = static fn (): MockResponse => new MockResponse('ok', ['starttransfer_time' => 0.25]);
    $kept = null;
    $this->application()->work = static function (SymfonyApplication $app) use (&$kept, $read): void {
        $kept = $app->http->request('GET', 'https://api.example.com');
        $read($kept);
    };

    $this->visit('/orders/42');

    expect($this->frames()->details(EntryKind::Http)->rows('duration_us'))->toBe([[250_000]]);
})->with([
    [static fn (ResponseInterface $response) => $response->getStatusCode()],
    [static fn (ResponseInterface $response) => $response->getHeaders()],
    [static fn (ResponseInterface $response) => $response->getContent()],
]);

it('streams together the responses of an entry, of the outside and of clients with other options', function () {
    $outside = $this->service(SymfonyApplication::class)->http->request('GET', 'https://outside.example.com');
    $this->application()->work = static function (SymfonyApplication $app) use ($outside): Response {
        $tenant = $app->http->withOptions(['headers' => ['X-Tenant' => 'a']]);
        $responses = [$app->http->request('GET', 'https://a.example.com'), $tenant->request('GET', 'https://b.example.com'), $outside];
        $text = '';
        foreach ($app->http->stream($responses) as $response => $chunk) {
            $text .= in_array($response, $responses, true) ? $chunk->getContent() : '?';
        }

        return new Response($text);
    };

    expect($this->visit('/orders/42')->getContent())->toBe('okokok')
        ->and($this->frames()->details(EntryKind::Http)->rows('label'))->toBe([['a.example.com'], ['b.example.com']]);
});

it('sends a request whose response the application reads as a PHP stream', function (bool $throw, int $status) {
    $this->remote->answer = static fn (): MockResponse => new MockResponse('body', ['http_code' => $status]);
    $this->application()->work = static function (SymfonyApplication $app) use ($throw): Response {
        $response = $app->http->request('GET', 'https://api.example.com');
        assert($response instanceof StreamableInterface);
        $stream = $response->toStream($throw);
        // The stream alone must keep what records.
        unset($response);

        return new Response((string) stream_get_contents($stream));
    };

    expect($this->visit('/orders/42')->getContent())->toBe('body')
        ->and($this->frames()->details(EntryKind::Http)->rows('label', 'status'))->toBe([['api.example.com', $status]]);
})->with([[true, 200], [false, 404]]);

it('sends a request that fails while the application reads its response as a PHP stream', function () {
    $this->remote->answer = static fn (): MockResponse => new MockResponse(info: ['error' => 'Connection refused']);
    $this->application()->work = static function (SymfonyApplication $app): void {
        $response = $app->http->request('GET', 'https://api.example.com');
        assert($response instanceof StreamableInterface);
        @stream_get_contents($response->toStream(false));
    };

    $this->visit('/orders/42');

    expect($this->frames()->details(EntryKind::Http)->rows('status'))->toBe([[Entry::NO_RESPONSE]]);
});

it('refuses, like Symfony, to make a PHP stream of an error', function () {
    $this->remote->answer = static fn (): MockResponse => new MockResponse('no', ['http_code' => 404]);
    $this->application()->work = static function (SymfonyApplication $app): void {
        $response = $app->http->request('GET', 'https://api.example.com');
        assert($response instanceof StreamableInterface);
        expect(static fn () => $response->toStream())->toThrow(ClientException::class);
    };

    $this->visit('/orders/42');

    expect($this->frames()->entries()->rows('status'))->toBe([[200]]);
});
