<?php

declare(strict_types=1);

use Illuminate\Database\Eloquent\ModelNotFoundException;
use Illuminate\Foundation\Auth\User;
use Illuminate\Process\Factory;
use Illuminate\Process\PendingProcess;
use Illuminate\Support\Facades\Date;
use League\Flysystem\Filesystem;
use League\Flysystem\Local\LocalFilesystemAdapter;
use Symfony\Component\Process\Exception\ProcessTimedOutException;
use Symfony\Component\Process\Process;
use Veille\Masking\MessageMasker;
use Veille\Masking\Text;
use Veille\Tests\Support\MaskingVectors;

test('a message loses what looks like data', function (string $raw, string $masked) {
    expect(MessageMasker::message($raw, MaskingVectors::read()->messages['root'])->value)->toBe($masked);
})->with([...MaskingVectors::read()->messages['common'], ...MaskingVectors::read()->messages['php']]);

test('the end of a long message shows no value', function (string $raw, string $masked) {
    expect(MessageMasker::message($raw))->toEqual(new Text($masked, true));
})->with(MaskingVectors::read()->long_messages);

test('without a known root, no path is removed', function (string $root) {
    expect(MessageMasker::message('File /srv/app/a.csv is unreadable', $root)->value)->toBe('File /srv/app/a.csv is unreadable');
})->with(['', '/']);

test('a long message is cut between two characters', function (int $times) {
    $message = MessageMasker::message(str_repeat('é ', $times));
    expect($message->truncated)->toBeTrue();
    expect(strlen($message->value))->toBeBetween(1020, 1024);
    expect(mb_check_encoding($message->value, 'UTF-8'))->toBeTrue();
})->with([600, 5000]);

test('the name of a queue stays readable', function (string $raw, string $masked) {
    expect(MessageMasker::queue($raw))->toBe($masked);
})->with([...MaskingVectors::read()->queues, ['raw' => "a\xff", 'masked' => 'a?']]);

test('the real errors of PHP and of the libraries keep no value', function (Closure $fail, string $expected) {
    $message = '';
    set_error_handler(static fn (int $level, string $message) => throw new ErrorException($message));
    try {
        $fail();
    } catch (Throwable $error) {
        $message = $error->getMessage();
    } finally {
        restore_error_handler();
    }
    expect(MessageMasker::message($message)->value)->toBe($expected);
})->with([
    'the output of a command' => [
        fn () => new PendingProcess(new Factory)->run('echo "John Smith"; echo secret canary >&2; exit 3')->throw(),
        'The command ? failed.  Exit Code: 3',
    ],
    'the output of a command, copied by Symfony' => [
        fn () => Process::fromShellCommandline('echo secret canary; exit 3', '/tmp')->mustRun(),
        'The command ? failed.  Exit Code: 3(Unknown error)',
    ],
    'a command that is too long' => [
        fn () => throw new ProcessTimedOutException(Process::fromShellCommandline('mysql -e "select 1" -psecret', timeout: 60), ProcessTimedOutException::TYPE_GENERAL),
        'The process ? exceeded the timeout of 60 seconds.',
    ],
    'a date' => [
        fn () => Date::parse('John Smith'),
        'Could not parse ?: Failed to parse time string (?) at position 0 (J): The timezone could not be found in the database',
    ],
    'a record' => [
        fn () => throw new ModelNotFoundException()->setModel(User::class, ['john-smith', 42]),
        'No query results for model [Illuminate\Foundation\Auth\User] ?',
    ],
    'a stored file' => [
        fn () => new Filesystem(new LocalFilesystemAdapter('/nowhere', lazyRootCreation: true))->fileSize('invoices/john-smith.pdf'),
        'Unable to retrieve the file_size for file at location: ?.',
    ],
]);

test('PHP 8.4 and 8.5 name the file that a function cannot read', function () {
    expect(MessageMasker::message('unlink(/srv/files/john smith.pdf): No such file or directory')->value)->toBe('unlink(?): No such file or directory');
    expect(MessageMasker::message('SplFileObject::__construct(/srv/files/john smith.pdf): Failed to open stream: No such file or directory')->value)
        ->toBe('SplFileObject::__construct(?): Failed to open stream: No such file or directory');
    expect(MessageMasker::message('SplFileInfo::openFile(/srv/files/john smith (1).pdf): Failed to open stream: No such file or directory')->value)
        ->toBe('SplFileInfo::openFile(?): Failed to open stream: No such file or directory');
    expect(MessageMasker::message('unlink(/srv/files/john smith (1).pdf): No such file or directory')->value)->toBe('unlink(?): No such file or directory');
    foreach (['storage/logs/a.log', 'storage/framework/views/a.php', 'bootstrap/cache/a.php'] as $file) {
        $message = "file_put_contents(/srv/app/$file): Failed to open stream: Permission denied";
        expect(MessageMasker::message($message, '/srv/app')->value)->toBe(str_replace('/srv/app/', '', $message));
    }
    expect(MessageMasker::message('fopen(/srv/app/storage/framework/sessions/Ab3): x', '/srv/app')->value)->toBe('fopen(?): x');
    expect(MessageMasker::message('require(app/helpers.php): Failed to open stream: No such file or directory')->value)
        ->toBe('require(app/helpers.php): Failed to open stream: No such file or directory');
});
