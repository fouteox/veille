<?php

declare(strict_types=1);

use Illuminate\Filesystem\Filesystem;
use phpmock\Mock;
use Veille\Tests\Support\Clock;
use Veille\Tests\Support\Directory;
use Veille\Tests\Support\Listener;
use Veille\Tests\Support\Protocol;
use Veille\Transport;

// The contract of the Unix stream, with a Veille that is absent, slow, cut or restarted.

/** Time left to Veille after it refused a connection, in microseconds. */
const RETRY_DELAY = 100_000;

// PHP remembers the first function it finds: these ones must exist before.
new Mock('Veille', 'usleep', usleep(...))->define();
new Mock('Veille', 'is_link', is_link(...))->define();

// No warning may reach the application, even if its error handler throws.
beforeEach(function () {
    $this->directory = Directory::temporary();
    $this->path = "$this->directory/events.sock";
    $this->handler = static fn (): never => throw new ErrorException('The error handler of the application was called');
    set_error_handler($this->handler);
    error_clear_last();
});

afterEach(function () {
    $handler = get_error_handler();
    restore_error_handler();
    new Filesystem()->deleteDirectory($this->directory);
    expect($handler)->toBe($this->handler, 'the error handler of the application was replaced')
        ->and(error_get_last())->toBeNull('PHP wrote a warning');
});

/** @return array{Transport, Listener} */
function connected(string $path): array
{
    $veille = new Listener($path);
    $transport = new Transport($path);
    expect($transport->send('k'))->toBeTrue();
    expect($veille->accept())->toBe(1);
    expect($veille->read())->toBe('k');

    return [$transport, $veille];
}

test('a path that cannot be used only loses the entry', function (string $path) {
    expect(new Transport($path)->send('a'))->toBeFalse();
    expect('.lost')->not->toBeFile();
})->with([
    'empty' => '',
    'null byte' => "x\0y",
    'too long' => '/'.str_repeat('a', 120),
    'absent' => '/absent/events.sock',
]);

// PHP would cut it, and reach another socket.
test('a path that is too long reaches nothing and leaves no file', function () {
    $path = str_pad("$this->directory/", Transport::MAX_PATH_BYTES + 1, 'a');
    $other = new Listener(substr($path, 0, -1));
    expect(new Transport($path)->send('a'))->toBeFalse();
    expect($other->accept())->toBe(0);
    expect("$path.lost")->not->toBeFile();
});

test('the longest path that Linux accepts works', function () {
    $path = str_pad("$this->directory/", Transport::MAX_PATH_BYTES, 'a');
    $veille = new Listener($path);
    expect(strlen($path))->toBe(PHP_OS_FAMILY === 'Darwin' ? 103 : 107)
        ->and(new Transport($path)->send('a'))->toBeTrue()
        ->and($veille->accept())->toBe(1);
});

test('it connects again after a delay, without sending anything twice', function () {
    $transport = new Transport($this->path);
    expect($transport->send('a'))->toBeFalse();
    $veille = new Listener($this->path);
    expect($transport->send('b'))->toBeFalse();
    expect($veille->accept())->toBe(0, 'connected before the delay');
    Clock::advance(RETRY_DELAY);
    expect($transport->send('c'))->toBeTrue();
    expect($transport->send('d'))->toBeTrue();
    expect($veille->accept())->toBe(1);
    expect($veille->read())->toBe('cd');
});

// With "composer dev", a worker starts at the same time as Veille, and another one may listen elsewhere.
test('it moves to the Veille of the application, even if it starts later', function () {
    $shared = new Listener("$this->directory/shared.sock");
    $transport = new Transport("$this->directory/shared.sock", localPath: $this->path);
    expect($transport->send('a'))->toBeTrue();
    $veille = new Listener($this->path);
    touch("$this->path.pid");
    expect($transport->send('b'))->toBeTrue();
    expect($veille->accept())->toBe(1);
    expect($veille->read())->toBe('b');
    expect($shared->accept())->toBe(1);
    expect($shared->read())->toBe('a');
});

test('it moves to the Veille of the application at once after a refusal', function () {
    $transport = new Transport("$this->directory/absent.sock", localPath: $this->path);
    expect($transport->send('a'))->toBeFalse();
    $veille = new Listener($this->path);
    touch("$this->path.pid");
    expect($transport->send('b'))->toBeTrue();
    expect($veille->accept())->toBe(1);
    expect($veille->read())->toBe('b');
});

// Nobody reads, and the buffer fills up. The call returns, and never writes a part of a frame.
test('a full buffer drops whole frames', function () {
    [$transport, $veille] = connected($this->path);
    $frame = str_repeat('0123456789abcdef', 16);
    $sent = 0;
    while ($transport->send($frame)) {
        expect(++$sent)->toBeLessThan(100_000);
    }
    expect($veille->read())->toBe(str_repeat($frame, $sent));
    expect($transport->send('e'))->toBeTrue();
    expect($veille->accept())->toBe(0, 'the full stream was replaced');
    expect($veille->read())->toBe('e');
});

// An idle worker does not lose its next job.
test('a restart between two sends loses nothing', function () {
    [$transport, $veille] = connected($this->path);
    $veille->stop();
    $veille = new Listener($this->path);
    expect($transport->send('f'))->toBeTrue();
    expect($transport->send('g'))->toBeTrue();
    expect($veille->accept())->toBe(1);
    expect($veille->read())->toBe('fg');
    expect("$this->path.lost")->not->toBeFile();
});

test('it goes on after a stop', function () {
    [$transport, $veille] = connected($this->path);
    $veille->stop();
    expect($transport->send('lost'))->toBeFalse();
    $veille = new Listener($this->path);
    Clock::advance(RETRY_DELAY);
    expect($transport->send('g'))->toBeTrue();
    expect($veille->accept())->toBe(1);
    expect($veille->read())->toBe('g');
});

// Larger than the buffer, a send leaves cut. The stream is closed, so that the next ones are not shifted.
test('a cut send closes the stream', function () {
    [$transport, $veille] = connected($this->path);
    expect($transport->send(str_repeat('x', 16 << 20)))->toBeFalse();
    expect($veille->read())->not->toBe('');
    expect($veille->isClosed())->toBeTrue();
    expect($transport->send('h'))->toBeTrue();
    expect($veille->accept())->toBe(1);
    expect($veille->read())->toBe('h');
});

test('a stream that stayed silent is replaced', function () {
    [$transport, $veille] = connected($this->path);
    Clock::advance(29_999_999);
    expect($transport->send('h'))->toBeTrue();
    expect($veille->accept())->toBe(0, 'replaced too early');
    expect($veille->read())->toBe('h');
    Clock::advance(30_000_000);
    expect($transport->send('i'))->toBeTrue();
    expect($veille->accept())->toBe(1);
    expect($veille->read())->toBe('i');
});

// The child opens its own stream, and does not close that of its parent.
test('a fork opens its own stream', function () {
    [$transport, $veille] = connected($this->path);
    $pid = pcntl_fork();
    if ($pid === 0) {
        $transport->send('l');
        // Without going back to PHPUnit, of which this process is only a copy.
        posix_kill(posix_getpid(), SIGKILL);
    }
    pcntl_waitpid($pid, $status);
    expect($veille->accept())->toBe(1);
    expect($veille->read())->toBe('l');
    $veille->forgetLast();
    expect($transport->send('m'))->toBeTrue();
    expect($veille->accept())->toBe(0);
    expect($veille->read())->toBe('m');
});

// The losses outlive the process that suffered them, as events and not as sends.
test('the losses are left to Veille', function () {
    expect(new Transport($this->path)->send('a', 12))->toBeFalse();
    expect(new Transport($this->path)->send('b', 1001))->toBeFalse();
    expect(file_get_contents("$this->path.".Protocol::read()->lossesExtension))->toBe(pack('NN', 12, 1001));
});

test('the file of the losses has a limit', function () {
    file_put_contents("$this->path.lost", str_repeat("\0", 1 << 20));
    expect(new Transport($this->path)->send('c', 5))->toBeFalse();
    expect(filesize("$this->path.lost"))->toBe(1 << 20);
});

test('an absent folder is never created', function () {
    expect(new Transport("$this->directory/absent/events.sock")->send('d'))->toBeFalse();
    expect("$this->directory/absent")->not->toBeDirectory();
});

// Veille is reading the losses: the application does not wait.
test('a locked file of losses does not hold the application', function () {
    $reader = new SplFileObject("$this->path.lost", 'x+');
    expect($reader->flock(LOCK_EX))->toBeTrue();
    expect(new Transport($this->path)->send('c', 5))->toBeFalse();
    expect(filesize("$this->path.lost"))->toBe(0);
});

// The reading lasts less than a millisecond: it ends during the first pause.
test('a loss is written as soon as Veille has read the previous ones', function () {
    $reader = new SplFileObject("$this->path.lost", 'x+');
    expect($reader->flock(LOCK_EX))->toBeTrue();
    $pause = new Mock('Veille', 'usleep', static fn (): bool => $reader->flock(LOCK_UN));
    $pause->enable();
    expect(new Transport($this->path)->send('c', 5))->toBeFalse();
    expect(file_get_contents("$this->path.lost"))->toBe(pack('N', 5));
});

// PHP-FPM may give a stream that another request has opened, or a new one.
test('the name of the application comes with each send', function () {
    $veille = new Listener($this->path);
    $transport = new Transport($this->path, name: 'Shop:');
    expect($transport->send('a'))->toBeTrue();
    expect($transport->send('b'))->toBeTrue();
    expect($veille->accept())->toBe(1);
    expect($veille->read())->toBe('Shop:aShop:b');
});

test('the name is not a loss', function () {
    $name = pack('n', 2).'me';
    expect(new Transport($this->path, name: $name)->send('a', 12))->toBeFalse();
    expect(file_get_contents("$this->path.lost"))->toBe(pack('N', 12));
});

// Veille gets the complete frames of a cut send: they are not losses.
test('a cut send only counts what is missing', function (int $bytes, string $name) {
    $veille = new Listener($this->path);
    $count = 40_000;
    $frame = pack('n', $bytes).str_repeat('x', $bytes);
    expect(new Transport($this->path, name: $name)->send(str_repeat($frame, $count), $count))->toBeFalse();
    expect($veille->accept())->toBe(1);
    $received = intdiv(strlen($veille->read()) - strlen($name), strlen($frame));
    expect($received)->toBeGreaterThan(0);
    expect(file_get_contents("$this->path.lost"))->toBe(pack('N', $count - $received));
})->with([
    'in a frame' => [1000, pack('n', 4).'Shop'],
    // Where Linux cuts frames of 128 bytes.
    'between two frames' => [126, ''],
]);

test('the report of the losses neither follows a link nor waits for a pipe', function () {
    file_put_contents("$this->directory/file", 'ours');
    symlink("$this->directory/file", "$this->path.lost");
    expect(new Transport($this->path)->send('a'))->toBeFalse()
        ->and(file_get_contents("$this->directory/file"))->toBe('ours');
    unlink("$this->directory/file");
    expect(new Transport($this->path)->send('a'))->toBeFalse()
        ->and("$this->directory/file")->not->toBeFile();
    unlink("$this->path.lost");
    posix_mkfifo("$this->path.lost", 0622);
    // Without this, the process would wait for a reader that never comes.
    expect(new Transport($this->path)->send('a'))->toBeFalse();
});

test('a link that comes just before the report of the losses is opened gets nothing', function () {
    touch("$this->directory/file");
    new Mock('Veille', 'is_link', function (string $path): bool {
        symlink("$this->directory/file", $path);

        return false;
    })->enable();

    expect(new Transport($this->path)->send('a'))->toBeFalse()
        ->and("$this->path.lost")->toBeFile()
        ->and(filesize("$this->directory/file"))->toBe(0);
});
