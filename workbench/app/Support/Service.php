<?php

declare(strict_types=1);

namespace Workbench\App\Support;

use GuzzleHttp\Client;
use GuzzleHttp\Promise\PromiseInterface;
use Illuminate\Http\Client\Pool;
use Illuminate\Support\Facades\Http;
use Psr\Http\Message\ResponseInterface;
use Workbench\App\Jobs\WaitsForResponses;

/** Calls another service, whose address holds an account, as some configurations do. */
final class Service
{
    private const string UNREACHABLE = 'http://127.0.0.1:1/'.Canary::VALUE;

    /** @var list<PromiseInterface<ResponseInterface, mixed>> requests sent, not finished yet */
    public static array $pending = [];

    public static function throughLaravel(string $url): int
    {
        Http::withToken(Canary::VALUE)->post("$url/customers/".Canary::VALUE.'?key='.Canary::VALUE, ['name' => Canary::VALUE]);
        Http::retry(2, 1, throw: false)->get("$url/broken");
        Http::get("$url/moved");
        Http::pool(fn (Pool $pool): array => [
            $pool->as('one')->get("$url/slow"),
            $pool->as('two')->get("$url/slow"),
            $pool->as('hurried')->timeout(0.05)->get("$url/slow"),
        ]);
        rescue(fn () => Http::get(self::UNREACHABLE), report: false);

        return 0;
    }

    /** The same calls, from a package that creates its own client. */
    public static function throughPackage(string $url): int
    {
        $measured = 0;
        $client = new Client(['on_stats' => function () use (&$measured): void {
            $measured++;
        }]);
        $client->post("$url/customers/".Canary::VALUE.'?key='.Canary::VALUE, ['json' => ['name' => Canary::VALUE]]);
        rescue(fn () => $client->get("$url/broken"), report: false);
        $client->get("$url/moved");
        // Finished during another job, they still belong to the command that sent them.
        self::$pending = [$client->getAsync("$url/slow"), $client->getAsync("$url/slow")];
        dispatch_sync(new WaitsForResponses);
        rescue(fn () => $client->get("$url/slow", ['timeout' => 0.05]), report: false);
        rescue(fn () => $client->get(self::UNREACHABLE), report: false);

        // The package still gets the measures it asked for.
        return $measured === 8 ? 0 : 1;
    }
}
