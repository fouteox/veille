<?php

declare(strict_types=1);

use Veille\Masking\HostMasker;

test('a host stays readable, without its account', function (string $raw, string $expected) {
    expect(HostMasker::mask($raw))->toBe($expected);
})->with([
    ['api.stripe.com', 'api.stripe.com'],
    ['s3.eu-west-3.amazonaws.com', 's3.eu-west-3.amazonaws.com'],
    ['10.0.0.5:9200', '10.0.0.5:9200'],
    ['localhost:12345', 'localhost:12345'],
    ['o4505123456.ingest.sentry.io', '*.ingest.sentry.io'],
    ['a1b2c3d4e5f6a7b8c9d0.execute-api.eu-west-1.amazonaws.com', '*.execute-api.eu-west-1.amazonaws.com'],
    ['550e8400-e29b-41d4-a716-446655440000.app.test:8443', '*.app.test:8443'],
]);
