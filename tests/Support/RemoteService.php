<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use Closure;
use Symfony\Component\HttpClient\Response\MockResponse;

/** What the Symfony application calls by HTTP. */
final class RemoteService
{
    /** @var ?Closure(string): MockResponse */
    public ?Closure $answer = null;

    public function __invoke(string $method, string $url): MockResponse
    {
        return ($this->answer ?? static fn (): MockResponse => new MockResponse('ok'))($url);
    }
}
