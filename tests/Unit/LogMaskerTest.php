<?php

declare(strict_types=1);

use Carbon\CarbonImmutable;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Foundation\Auth\User;
use Veille\Entries\EntryKind;
use Veille\Masking\LogMasker;
use Veille\Masking\MessageMasker;
use Veille\Masking\Text;
use Veille\Tests\Support\MaskingVectors;

test('a line keeps the numbers that lead to an order or a user', function (string $raw, string $masked) {
    expect(LogMasker::line($raw, root: MaskingVectors::read()->log['root'])->value)->toBe($masked);
})->with([...MaskingVectors::read()->log['messages']['common'], ...MaskingVectors::read()->log['messages']['php']]);

test('a private number is recognized however it is written', function (string $raw, string $masked) {
    expect(LogMasker::line($raw)->value)->toBe($masked);
})->with([
    'serialized' => ['a:2:{s:3:"pin";i:4829;s:2:"id";i:12;}', 'a:2:{s:3:?;i:?;s:2:?;i:12;}'],
    'in a sentence' => ['Your code is 4829, exit code is 1', 'Your code is ?, exit code is 1'],
    'the end of a card' => ['Visa xxxx 4242 for order 4242', 'Visa xxxx ? for order 4242'],
    'a name of its own' => ['whatsapp: 91234567, dob: 19850312', 'whatsapp: ?, dob: ?'],
    'but not a long reference' => ['INVOICE-2026-000123 paid', 'INVOICE-2026-000123 paid'],
]);

test('a context gives its names, its numbers and nothing of its texts', function (array $context, string $line) {
    expect(LogMasker::context($context))->toBe($line);
})->with(MaskingVectors::read()->log['contexts']);

test('a line hides at least what an error hides, except short numbers', function (string $raw) {
    $error = MessageMasker::message($raw)->value;
    $line = LogMasker::line($raw)->value;
    // What is left once every number is gone.
    $words = static fn (string $text): array => preg_match_all('~\pL+~u', $text, $found) > 0 ? $found[0] : [];
    expect(array_diff($words($line), $words($error)))->toBe([]);
})->with(array_column([...MaskingVectors::read()->messages['common'], ...MaskingVectors::read()->messages['php']], 'raw'));

test('an object gives its class, and a record its number', function () {
    $user = static fn (mixed $id): User => new User()->forceFill(['id' => $id, 'name' => 'Smith']);
    $secret = new class('Smith')
    {
        public function __construct(public string $name) {}
    };
    // Without its number, a strict application throws when somebody asks for it.
    User::preventAccessingMissingAttributes();
    $partial = new User()->newFromBuilder(['name' => 'Smith']);
    $context = ['by' => $user(7), 'new' => $user(null), 'partial' => $partial, 'kind' => EntryKind::Job, 'round' => RoundingMode::HalfEven, 'at' => new ArrayObject(['Smith']), 'any' => $secret, 'exception' => new LogicException('Smith'), 'file' => STDIN];

    expect(LogMasker::context($context))->toBe('by=User(7) new=User(null) partial=User(null) kind=2 round=HalfEven at=ArrayObject any=class@anonymous file=?');
})->after(fn () => User::preventAccessingMissingAttributes(false));

test('a record known by several columns, or by none, stops nothing', function (?array $key, string $expected) {
    $stock = new class extends Model
    {
        public $incrementing = false;
    };
    new ReflectionProperty(Model::class, 'primaryKey')->setValue($stock, $key);
    $stock->forceFill(['shop_id' => 1, 'product_id' => 2, 'access_code' => 482193]);

    set_error_handler(static fn (int $level, string $message) => throw new ErrorException($message));
    try {
        $line = LogMasker::context(['stock' => $stock, 'left' => 3]);
    } finally {
        restore_error_handler();
    }

    expect($line)->toBe("stock=Model@anonymous($expected) left=3");
})->with([[['shop_id', 'product_id'], '1,2'], [['shop_id', 'access_code'], '1,?'], [null, '']]);

test('a date stays, whatever its class', function () {
    $at = new DateTimeImmutable('2026-12-26 03:12:45.123456', new DateTimeZone('Europe/Paris'));
    expect(LogMasker::context(['at' => $at, 'paid' => CarbonImmutable::instance($at)]))
        ->toBe('at=2026-12-26T03:12:45+01:00 paid=2026-12-26T03:12:45+01:00');
});

test('a number that is not one stops nothing', function () {
    set_error_handler(static fn (int $level, string $message) => throw new ErrorException($message));
    expect(LogMasker::context(['order' => 12, 'ratio' => NAN, 'rate' => INF]))->toBe('order=12 ratio=? rate=?');
})->after(fn () => restore_error_handler());

test('a name in another encoding may announce a secret', function (string $key) {
    expect(LogMasker::context([mb_convert_encoding($key, 'ISO-8859-1', 'UTF-8') => '4829', 'order' => 7]))->toBe('?=? order=7');
})->with(['Téléphone portable', 'code sécurité pin', 'numéro']);

test('a context has bounds', function () {
    $loop = ['id' => 1];
    $loop['self'] = &$loop;
    expect(LogMasker::context($loop))->toBe('id=1 self.id=1 self.self.id=1 self.self.self.id=1 self.self.self.self.id=1 self.self.self.self.self=?');
    expect(explode(' ', LogMasker::context(range(1, 10_000))))->toHaveCount(50);
});

test('a line is cut with its context', function () {
    $line = LogMasker::line('Order paid', LogMasker::context(array_fill_keys(array_map(static fn (int $i): string => str_repeat('k', 60).$i, range(1, 40)), 1)));
    expect($line->truncated)->toBeTrue()
        ->and($line->value)->toStartWith('Order paid kkk')->toHaveLength(1024);
    expect(LogMasker::line('', 'id=1')->value)->toBe('id=1');
    expect(LogMasker::line('{"id":1}'.str_repeat(' ', 9000))->truncated)->toBeTrue()
        ->and(LogMasker::line((string) json_encode([str_repeat('a', 60) => [str_repeat('b', 60) => range(1, 50)]]))->truncated)->toBeTrue();
});

test('a message gives the values of its context, as masked as in the context', function (string $message, string $expected) {
    $context = ['id' => 1204, 'name' => 'Smith', 'status' => 'paid', 'token' => 12, 'user.id' => 7, 'verification.code' => 4829, 'at' => new DateTimeImmutable('2026-01-02T03:04:05Z')];

    expect(LogMasker::fill($message, $context))->toBe($expected);
})->with([
    ['Order {id} of {name}: {status}', 'Order 1204 of ?: ?'],
    'a secret, even short' => ['Token {token}', 'Token ?'],
    'a secret in two words' => ['Code {verification.code}', 'Code ?'],
    'a name with a dot' => ['User {user.id} at {at}', 'User 7 at 2026-01-02T03:04:05+00:00'],
    'nothing to put there' => ['{missing} {} {"id": 1}', '{missing} {} {"id": 1}'],
    // A message that is not in UTF-8 is still written.
    'another encoding' => ["Caf\xe9 {id}", "Caf\xe9 1204"],
]);

it('hides the JSON of a long message, and what follows', function () {
    $line = 'Payload {"session": 91234567, "order": "'.str_repeat('x', MessageMasker::MAX_BYTES - 40).'"} refused for marie.canary@example.test';

    expect(LogMasker::line(substr($line, 0, MessageMasker::MAX_BYTES + 1)))->toEqual(new Text('Payload {?}', true));
});
