<?php

declare(strict_types=1);

use Symfony\Component\DependencyInjection\Container;
use Symfony\Component\DependencyInjection\ParameterBag\ContainerBag;
use Symfony\Component\DependencyInjection\ParameterBag\ParameterBag;
use Symfony\Component\EventDispatcher\EventDispatcherInterface;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpFoundation\StreamedResponse;
use Symfony\Component\HttpKernel\Event\ExceptionEvent;
use Symfony\Component\HttpKernel\Event\ResponseEvent;
use Symfony\Component\HttpKernel\Exception\NotFoundHttpException;
use Symfony\Component\HttpKernel\HttpKernel;
use Symfony\Component\HttpKernel\HttpKernelInterface;
use Symfony\Component\HttpKernel\KernelEvents;
use Symfony\Component\Security\Core\Authentication\Token\Storage\TokenStorage;
use Symfony\Component\Security\Core\Authentication\Token\UsernamePasswordToken;
use Symfony\Component\Security\Core\User\UserInterface;
use Veille\Entries\Entry;
use Veille\Entries\EntryKind;
use Veille\Entries\Flag;
use Veille\Recorders\EntryTracker;
use Veille\Symfony\Recorders\CurrentUser;
use Veille\Tests\Support\SymfonyApplication;
use Veille\Tests\Support\Unavailable;

it('sends a request and its queries, without any private value', function () {
    $this->application()->work = static fn (SymfonyApplication $app) => $app->database->fetchOne("select 1 where 'x' <> ? and 'Zq9canary' <> 'a'", [CANARY]);

    $this->visit('/orders/42?token='.CANARY, server: ['HTTP_AUTHORIZATION' => 'Bearer '.CANARY, 'HTTP_COOKIE' => 'auth='.CANARY]);

    $frames = $this->frames();
    expect($frames->entries()->rows('kind', 'label', 'status', 'query_count'))->toBe([[EntryKind::Request->value, 'GET /orders/{id}', 200, 1]])
        ->and(array_values($frames->labels()))->toBe(['select ? where ? <> ? and ? <> ?'])
        ->and($this->veille->bytes())->not->toContain(CANARY);
});

it('names a request by its method and the path of its route', function (string $method, string $uri, string $label, int $status) {
    $this->visit($uri, $method);

    expect($this->frames()->entries()->rows('label', 'status'))->toBe([[$label, $status]]);
})->with([
    ['POST', '/orders/42', 'POST /orders/{id}', 200],
    'one path for each language' => ['GET', '/fr/commandes/42', 'GET /fr/commandes/{id}', 200],
    'an unknown method' => [CANARY, '/fr/commandes/42', 'HTTP /fr/commandes/{id}', 200],
    'no route' => ['GET', '/'.CANARY, 'HTTP (unmatched route)', 404],
    'a refused method' => ['PUT', '/orders/42', 'HTTP (unmatched route)', 405],
]);

it('leaves the toolbar and the profiler of the developer', function (string $uri) {
    $this->visit($uri);

    expect($this->frames()->entries())->toBeEmpty();
})->with(['/_wdt/styles', '/_profiler']);

it('names the line of a template that repeats a query', function () {
    $this->application()->work = static fn (SymfonyApplication $app) => new Response($app->twig->render('orders.html.twig', ['database' => $app->database]));

    $this->visit('/orders/42');

    expect($this->frames()->entries()->rows('query_count', 'repeat_max', 'repeat_location'))->toBe([[6, 6, 'templates/orders.html.twig:4']]);
});

it('sends the exception of a request that fails', function () {
    $this->application()->work = static fn () => throw new LogicException('password='.CANARY);

    expect($this->visit('/orders/42')->getStatusCode())->toBe(500);

    [$entry] = $this->frames()->entries();
    expect($entry->get('status', 'exception_class', 'message'))->toBe([500, 'LogicException', 'password=?'])
        ->and($entry->text('stack'))->toStartWith('[external]/RequestTest.php:'.(__LINE__ - 6));
});

it('sends the exception of the application, not the one that Symfony puts around it', function () {
    $this->application()->work = static fn () => throw new Unavailable('No payment');

    expect($this->visit('/orders/42')->getStatusCode())->toBe(503)
        ->and($this->frames()->entries()->rows('status', 'exception_class'))->toBe([[503, Unavailable::class]]);
});

it('does not take a refusal for an error', function (string $uri, int $status) {
    expect($this->visit($uri)->getStatusCode())->toBe($status)
        ->and($this->frames()->entries()->rows('status', 'exception_class'))->toBe([[$status, '']]);
})->with([['/forbidden', 403], ['/missing', 404], ['/account', 401]]);

it('does not take for an error an exception that the application answers', function () {
    $this->application()->work = static fn () => throw new LogicException;
    $this->listen(KernelEvents::EXCEPTION, static function (ExceptionEvent $event): void {
        $event->allowCustomResponseCode();
        $event->setResponse(new Response(status: 302));
    }, 64);

    $this->visit('/orders/42');

    expect($this->frames()->entries()->rows('status', 'exception_class'))->toBe([[302, '']]);
});

it('sends an exception that nothing answers', function () {
    $this->application()->work = static fn () => throw new LogicException;
    $this->listen(KernelEvents::EXCEPTION, static fn (ExceptionEvent $event) => $event->stopPropagation(), 64);

    expect(fn () => $this->visit('/orders/42'))->toThrow(LogicException::class)
        ->and($this->frames()->entries()->rows('status', 'exception_class'))->toBe([[500, 'LogicException']]);
});

it('sends what fails after the response, apart', function () {
    $this->application()->afterResponse = static function (SymfonyApplication $app): void {
        $app->database->fetchOne('select 1');
        $app->logger->error('The invoice was not sent', ['exception' => new LogicException('No printer')]);
    };

    $this->visit('/orders/42');

    [$request, $after] = $this->frames()->entries();
    expect($request->get('label', 'status', 'query_count', 'exception_class'))->toBe(['GET /orders/{id}', 200, 0, ''])
        ->and($after->get('label', 'status', 'exception_class'))->toBe(['GET /orders/{id}', Entry::ERROR_ONLY, 'LogicException'])
        ->and($after->has(Flag::COUNTED))->toBeTrue()
        ->and($after->id('trace_id'))->toBe($request->id('trace_id'));
});

it('sends a query that fails, with its text', function () {
    $this->application()->work = static fn (SymfonyApplication $app) => $app->database->fetchOne('select missing from orders where id = 42');

    $this->visit('/orders/42');

    $frames = $this->frames();
    expect($frames->entries()->rows('status', 'query_count', 'exception_class'))->toBe([[500, 1, 'Doctrine\DBAL\Exception\TableNotFoundException']])
        ->and($frames->details()->rows('status', 'label'))->toBe([[500, 'select missing from orders where id = ?']])
        // Doctrine puts two more exceptions under its own, which teach nothing.
        ->and($frames->entries()->sole()->text('stack'))->not->toContain('caused by');
});

it('leaves a request made inside another one in it', function (int $type) {
    $this->application()->work = function (SymfonyApplication $app) use ($type): Response {
        $app->work = static fn (SymfonyApplication $app) => $app->database->fetchOne('select 1');

        return $this->kernel->handle(Request::create('/en/orders/7'), $type);
    };

    $this->visit('/orders/42');

    expect($this->frames()->entries()->rows('label', 'query_count'))->toBe([['GET /orders/{id}', 1]]);
})->with([HttpKernelInterface::SUB_REQUEST, HttpKernelInterface::MAIN_REQUEST]);

it('counts once a request that the application gives to Symfony again', function () {
    $request = Request::create('/orders/42');
    $this->application()->work = function (SymfonyApplication $app) use ($request): Response {
        $app->work = null;

        return $this->kernel->handle($request, HttpKernelInterface::SUB_REQUEST);
    };

    $this->kernel->terminate($request, $this->kernel->handle($request));

    expect($this->frames()->entries()->rows('status'))->toBe([[200]]);
});

it('counts the time that a streamed response takes', function () {
    $this->application()->work = static fn (): Response => new StreamedResponse(static function (): void {
        usleep(20_000);
    });
    $request = Request::create('/orders/42');
    $response = $this->kernel->handle($request);
    $response->sendContent();
    $this->kernel->terminate($request, $response);

    expect($this->frames()->entries()->sole()->int('duration_us'))->toBeGreaterThan(20_000);
});

it('counts each request of a process from its own start', function () {
    $this->visit('/orders/42');
    $this->visit('/orders/42', server: ['REQUEST_TIME_FLOAT' => (string) (microtime(true) - 5)]);

    [$first, $second] = $this->frames()->entries();
    expect($first->int('duration_us'))->toBeLessThan(4_000_000)
        ->and($second->int('duration_us'))->toBeGreaterThan(4_000_000);
});

it('tells users apart without naming them', function () {
    foreach (['ada', 'ada', 'alan'] as $name) {
        $this->visit('/account', server: ['PHP_AUTH_USER' => $name, 'PHP_AUTH_PW' => 'secret']);
    }
    $this->visit('/orders/42');

    [$ada, $again, $alan, $nobody] = array_column($this->frames()->entries()->rows('user'), 0);
    expect($again)->toBe($ada)
        ->and($alan)->not->toBe($ada)
        ->and(in_array(0, [$ada, $alan], true))->toBeFalse()
        ->and($nobody)->toBe(0);
});

it('does not ask who the user is when the application has not', function () {
    $cookies = $this->visit('/account', server: ['PHP_AUTH_USER' => 'ada', 'PHP_AUTH_PW' => 'secret'])->headers->getCookies();

    // The firewall is lazy: this page does not need the user that the session holds.
    $this->visit('/orders/42', cookies: [$cookies[0]->getName() => $cookies[0]->getValue()]);
    $this->visit('/account', cookies: [$cookies[0]->getName() => $cookies[0]->getValue()]);

    [$first, $unread, $read] = $this->frames()->entries()->rows('user');
    expect($unread)->toBe([0])
        ->and($read)->toBe($first);
});

it('counts no user without a secret, and says nothing of it', function () {
    $this->start(['APP_SECRET' => '']);

    expect($this->visit('/account', server: ['PHP_AUTH_USER' => 'ada', 'PHP_AUTH_PW' => 'secret'])->getStatusCode())->toBe(200)
        ->and($this->frames()->entries()->rows('user'))->toBe([[0]]);
});

it('counts the user as unknown when the application cannot name it', function () {
    $user = new class implements UserInterface
    {
        public function getRoles(): array
        {
            return [];
        }

        public function eraseCredentials(): void {}

        public function getUserIdentifier(): string
        {
            throw new LogicException;
        }
    };
    $tokens = new TokenStorage;
    $tokens->setToken(new UsernamePasswordToken($user, 'main'));
    $user = new CurrentUser(new ContainerBag(new Container(new ParameterBag(['kernel.secret' => 'secret']))), $tokens);

    expect($user->fingerprint())->toBe(0);
});

it('sends each page that a cache asks for before it answers', function () {
    $start = microtime(true) - 5;
    $page = Request::create('/orders/42', server: ['REQUEST_TIME_FLOAT' => $start]);
    $response = $this->kernel->handle($page);
    $this->application()->work = static fn (): Response => new Response(status: 404);
    $this->kernel->handle(Request::create('/account', server: ['REQUEST_TIME_FLOAT' => $start, 'PHP_AUTH_USER' => 'ada', 'PHP_AUTH_PW' => 'secret']));
    $this->kernel->terminate($page, $response);

    [$page, $fragment] = $this->frames()->entries();
    expect($page->get('label', 'status'))->toBe(['GET /orders/{id}', 200])
        ->and($page->int('duration_us'))->toBeGreaterThan(4_000_000)
        ->and($fragment->get('label', 'status'))->toBe(['GET /account', 404])
        ->and($fragment->int('duration_us'))->toBeLessThan(4_000_000);
});

it('sends the error of a listener that fails instead of answering an exception', function () {
    $this->application()->work = static fn () => throw new LogicException('No stock');
    $this->listen(KernelEvents::EXCEPTION, static fn () => throw new DomainException('No template'), 64);
    $kernel = $this->kernel->getContainer()->get('http_kernel');
    assert($kernel instanceof HttpKernel);
    $request = Request::create('/orders/42');
    try {
        $this->kernel->handle($request);
    } catch (DomainException $error) {
        // What the error handler of Symfony does, then the end of the process.
        // @phpstan-ignore method.internal
        expect(fn () => $kernel->terminateWithException($error, $request))->toThrow(DomainException::class);
    }
    $this->tracker()->record(static function (EntryTracker $tracker): void {
        $tracker->status = 500;
        $tracker->processEnded();
    });

    expect($this->frames()->entries()->rows('status', 'message'))->toBe([[500, 'No template']]);
});

it('takes no refusal for an error when a listener makes it of an exception', function () {
    $this->application()->work = static fn () => throw new LogicException('No stock');
    $this->listen(KernelEvents::EXCEPTION, static fn (ExceptionEvent $event) => $event->getThrowable() instanceof NotFoundHttpException
        ? $event->setResponse(new Response(status: 404))
        : throw new NotFoundHttpException, 64);
    $request = Request::create('/orders/42');
    expect(fn () => $this->kernel->handle($request))->toThrow(NotFoundHttpException::class);

    // What the error handler of Symfony does with it, without sending its page.
    $event = new ExceptionEvent($this->kernel, $request, HttpKernelInterface::MAIN_REQUEST, new NotFoundHttpException);
    $this->service(EventDispatcherInterface::class, 'event_dispatcher')->dispatch($event, KernelEvents::EXCEPTION);
    $this->kernel->terminate($request, $event->getResponse() ?? new Response);

    expect($this->frames()->entries()->rows('status', 'exception_class'))->toBe([[404, '']]);
});

it('sends a request that fails without any response in a worker that goes on', function () {
    $this->application()->work = static fn () => throw new LogicException('No stock');
    $this->listen(KernelEvents::EXCEPTION, static fn () => throw new DomainException('No template'), 64);
    expect(fn () => $this->visit('/orders/42'))->toThrow(DomainException::class);
    $this->application()->work = null;
    usleep(300_000);

    $this->visit('/orders/42');

    $entries = $this->frames()->entries();
    expect($entries->rows('status', 'message'))->toBe([[500, 'No stock'], [200, '']])
        ->and($entries[0]->int('duration_us'))->toBeLessThan(300_000);
});

it('counts the time of each request that fails without any response', function () {
    $this->application()->work = static fn () => throw new LogicException;
    $this->listen(KernelEvents::EXCEPTION, static fn () => throw new DomainException, 64);
    expect(fn () => $this->visit('/orders/42'))->toThrow(DomainException::class);
    $this->application()->work = static function (): never {
        usleep(300_000);
        throw new LogicException;
    };
    expect(fn () => $this->visit('/orders/42'))->toThrow(DomainException::class);
    $this->application()->work = null;

    $this->visit('/orders/42');

    expect($this->frames()->entries()[1]->int('duration_us'))->toBeGreaterThan(300_000);
});

it('does not count the time until the next request when nothing tells the end of one', function () {
    // The cache of Symfony had the page, and asked only for its fragment.
    $this->kernel->handle(Request::create('/orders/42'));
    usleep(300_000);

    $this->visit('/account');

    expect($this->frames()->entries()[0]->int('duration_us'))->toBeLessThan(300_000);
});

it('does not count again a request whose end fails', function () {
    $this->application()->afterResponse = static fn () => throw new LogicException;
    $kernel = $this->kernel->getContainer()->get('http_kernel');
    assert($kernel instanceof HttpKernel);
    $request = Request::create('/orders/42');
    $response = $this->kernel->handle($request);
    try {
        $this->kernel->terminate($request, $response);
    } catch (LogicException $error) {
        // What the error handler of Symfony does.
        // @phpstan-ignore method.internal
        expect(fn () => $kernel->terminateWithException($error, $request))->toThrow($error);
    }

    expect($this->frames()->entries()->rows('status', 'exception_class'))->toBe([[200, ''], [Entry::ERROR_ONLY, 'LogicException']]);
});

it('keeps the status that the application chooses last', function () {
    $this->listen(KernelEvents::RESPONSE, static fn (ResponseEvent $event) => $event->getResponse()->setStatusCode(418), -1024);

    $this->visit('/orders/42');

    expect($this->frames()->entries()->rows('status'))->toBe([[418]]);
});

it('keeps the status and the error of a page whose response a listener refuses each time', function () {
    $this->listen(KernelEvents::RESPONSE, static fn (ResponseEvent $event) => $event->isMainRequest() ? throw new LogicException('No header') : null);

    expect($this->visit('/orders/42')->getStatusCode())->toBe(500)
        ->and($this->frames()->entries()->rows('status', 'message'))->toBe([[500, 'No header']]);
});

it('sends at once an error that is logged after the response', function () {
    $this->application()->afterResponse = static fn (SymfonyApplication $app) => $app->logger->error('Printer off');

    $this->visit('/orders/42');

    expect($this->frames()->entries()->rows('status', 'message'))->toBe([[200, ''], [Entry::ERROR_ONLY, 'Printer off']]);
});
