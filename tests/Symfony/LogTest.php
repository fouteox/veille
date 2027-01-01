<?php

declare(strict_types=1);

use Monolog\Logger;
use Symfony\Component\DependencyInjection\ChildDefinition;
use Symfony\Component\DependencyInjection\ContainerBuilder;
use Symfony\Component\DependencyInjection\Definition;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;
use Veille\Entries\EntryKind;
use Veille\Symfony\LogPass;
use Veille\Tests\Support\SymfonyApplication;

/** What an application writes while it answers a request. */
function write(SymfonyApplication $app): void
{
    $app->logger->info('Order {id} paid by {name}', ['id' => 1204, 'name' => 'Ada '.CANARY, 'token' => CANARY]);
    $app->paymentLogger->debug('Bank called');
}

it('sends every line of the application, of any channel, when the setting asks for it', function () {
    $this->start(['VEILLE_LOGS' => 'true']);
    $this->application()->work = write(...);

    $this->visit('/orders/42');

    expect($this->frames()->details(EntryKind::Line)->rows('status', 'label'))
        ->toBe([[200, 'Order 1204 paid by ? id=1204 name=? token=?'], [100, 'Bank called']]);
});

it('sends no line by default', function () {
    $this->application()->work = write(...);

    $this->visit('/orders/42');

    expect($this->frames()->details())->toBeEmpty();
});

it('sends the last lines with an error, but not the messages that Symfony writes at each step', function () {
    $this->application()->work = static function (SymfonyApplication $app): never {
        write($app);
        throw new LogicException;
    };

    $this->visit('/orders/42');

    expect($this->frames()->details(EntryKind::Log)->rows('label'))->toBe([['Order 1204 paid by ?'], ['Bank called']]);
});

it('takes a logged error for an error, from the line that logs it', function () {
    $this->application()->work = static fn (SymfonyApplication $app) => $app->logger->error('Stock of {sku} is wrong', ['sku' => 'A1']);

    $this->visit('/orders/42');

    [$entry] = $this->frames()->entries();
    expect($entry->get('status', 'exception_class', 'message'))->toBe([200, 'Log::error', 'Stock of ? is wrong'])
        ->and($entry->text('stack'))->toStartWith('[external]/LogTest.php:'.(__LINE__ - 6));
});

it('counts an exception once when the application logs it and lets it through', function () {
    $this->application()->work = static function (SymfonyApplication $app): never {
        $error = new LogicException('No stock');
        $app->logger->critical('Failed', ['exception' => $error]);
        throw $error;
    };

    $this->visit('/orders/42');

    expect($this->frames()->entries()->rows('status', 'exception_class', 'message'))->toBe([[500, 'LogicException', 'No stock']]);
});

it('leaves the refusals and the deprecations, that no one can count', function () {
    $this->start(['VEILLE_LOGS' => 'true']);
    // As the error handler of Symfony does.
    $this->application()->work = static fn (SymfonyApplication $app) => $app->deprecationLogger->info('Too old');

    $this->visit('/missing');
    $this->visit('/orders/42');

    expect($this->frames()->details())->toBeEmpty()
        ->and($this->frames()->entries()->rows('exception_class'))->toBe([[''], ['']]);
});

it('keeps a refusal that the application logs itself', function () {
    $this->start(['VEILLE_LOGS' => 'true']);
    $this->application()->work = static fn (SymfonyApplication $app) => $app->logger->warning('Order unknown', ['exception' => new NotFoundHttpException]);

    $this->visit('/orders/42');

    expect($this->frames()->details(EntryKind::Line)->rows('label'))->toBe([['Order unknown']]);
});

it('leaves a refusal that the application logs in a channel of its own', function () {
    $this->application()->work = static fn () => throw new OutOfBoundsException('Unknown order');

    expect($this->visit('/orders/42')->getStatusCode())->toBe(404)
        ->and($this->frames()->entries()->rows('exception_class'))->toBe([['']]);
});

it('masks every message when the setting asks for it', function () {
    $this->start(['VEILLE_LOGS' => 'true', 'VEILLE_MASK_MESSAGES' => 'true']);
    $this->application()->work = static function (SymfonyApplication $app): never {
        write($app);
        throw new LogicException('For Ada');
    };

    $this->visit('/orders/42');

    expect($this->frames()->details())->toBeEmpty()
        ->and($this->frames()->entries()->rows('message'))->toBe([['[masked]']]);
});

it('leaves the lines to the handlers of the application, and receives those that they keep for themselves', function () {
    $this->application()->work = static fn (SymfonyApplication $app) => $app->logger->error('Bank closed');

    $this->visit('/orders/42');

    expect($this->application()->log->hasErrorThatContains('Bank closed'))->toBeTrue()
        ->and($this->frames()->entries()->rows('message'))->toBe([['Bank closed']]);
});

it('receives the warnings of Symfony, not its messages', function () {
    $this->start(['VEILLE_LOGS' => 'true']);
    $this->application()->work = static function (SymfonyApplication $app): void {
        $app->securityLogger->info('Checking');
        $app->securityLogger->warning('Too many attempts');
    };

    $this->visit('/orders/42');

    expect($this->frames()->details(EntryKind::Line)->rows('label'))->toBe([['Too many attempts']]);
});

it('finds the channels that MonologBundle 3.10 does not tag', function () {
    $container = new ContainerBuilder;
    $container->setDefinition('monolog.logger_prototype', new Definition(Logger::class)->setAbstract(true));
    $container->setDefinition('monolog.logger.payment', new ChildDefinition('monolog.logger_prototype'));

    new LogPass()->process($container);

    expect($container->getDefinition('monolog.logger.payment')->hasMethodCall('pushHandler'))->toBeTrue()
        ->and($container->getDefinition('monolog.logger_prototype')->hasMethodCall('pushHandler'))->toBeFalse();
});
