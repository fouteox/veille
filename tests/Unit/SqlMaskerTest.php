<?php

declare(strict_types=1);

use Veille\Masking\SqlMasker;
use Veille\Masking\Text;
use Veille\Tests\Support\MaskingVectors;

test('tables and columns stay, values go', function (string $dialect, string $raw, string $masked) {
    expect(SqlMasker::mask($raw, $dialect))->toEqual(new Text($masked));
})->with(MaskingVectors::read()->sql);

test('no value shows', function (string $dialect, string $value) {
    foreach (["select id from orders where ref = $value", "select id from orders where a = 'x' and ref = $value"] as $sql) {
        $template = SqlMasker::mask($sql, $dialect)->value;
        expect($template)->not->toContain(MaskingVectors::read()->canary);
        expect($template)->toMatch('~^(\[masked SQL\]$|select id from orders where )~');
    }
})->with(MaskingVectors::read()->sql_values);

// A bulk insert keeps a single template, even beyond the limit that is read. A cut does not reveal the body of a string.
test('a long query has a short template', function (string $dialect, string $raw, string $masked, bool $cut) {
    expect(SqlMasker::mask($raw, $dialect))->toEqual(new Text($masked, $cut));
})->with(MaskingVectors::read()->long_sql);

test('a cut reveals no value', function (string $open) {
    foreach (range(SqlMasker::MAX_BYTES - 60, SqlMasker::MAX_BYTES + 5) as $size) {
        $sql = 'select id from t where a = ? '.str_repeat(' ', $size - 60)." and b = $open".CANARY;
        expect(SqlMasker::mask($sql.str_repeat('x', 100), 'mysql')->value)->not->toContain(CANARY);
    }
})->with(["'", '"', '/*', '--']);

test('a worker remembers a limited number of masked queries', function () {
    $before = memory_get_usage();
    for ($i = 0; $i < 3000; $i++) {
        SqlMasker::mask("select c$i, ".str_repeat('a', 1900));
    }
    expect(memory_get_usage() - $before)->toBeLessThan(4 << 20);
});
