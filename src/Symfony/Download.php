<?php

declare(strict_types=1);

namespace Veille\Symfony;

use RuntimeException;
use Symfony\Component\HttpClient\HttpClient;

/**
 * Not with the client of the application, whose options could send a token, or accept any certificate for a program
 * that will run.
 */
final class Download
{
    private const int SECONDS = 300;

    public static function get(string $url): string
    {
        if (class_exists(HttpClient::class)) {
            return HttpClient::create()->request('GET', $url, ['max_duration' => self::SECONDS])->getContent();
        }
        $content = @file_get_contents($url, context: stream_context_create(['http' => ['timeout' => self::SECONDS]]));

        return $content === false ? throw new RuntimeException("$url: ".(error_get_last()['message'] ?? 'no response').'.') : $content;
    }
}
