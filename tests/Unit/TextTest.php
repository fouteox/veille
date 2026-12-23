<?php

declare(strict_types=1);

use Veille\Masking\Text;
use Veille\Tests\Support\MaskingVectors;

test('a text becomes one line of valid UTF-8, cut between two characters', function (string $hex, int $max_bytes, string $line, bool $cut) {
    expect(Text::line((string) hex2bin($hex), $max_bytes))->toEqual(new Text($line, $cut));
})->with(MaskingVectors::read()->lines);
