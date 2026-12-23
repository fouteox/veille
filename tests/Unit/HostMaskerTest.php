<?php

declare(strict_types=1);

use Veille\Masking\HostMasker;
use Veille\Tests\Support\MaskingVectors;

test('a host stays readable, without its account', function (string $raw, string $masked) {
    expect(HostMasker::mask($raw))->toBe($masked);
})->with(MaskingVectors::read()->hosts);
