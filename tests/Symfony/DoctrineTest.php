<?php

declare(strict_types=1);

use Doctrine\DBAL\Driver\PDO\SQLite\Driver;
use Veille\Symfony\Doctrine\QueryMiddleware;
use Veille\Tests\Support\SymfonyApplication;

it('counts every way to run a query, but not what holds a transaction together', function () {
    $this->application()->work = static function (SymfonyApplication $app): void {
        $app->database->transactional(static function () use ($app): void {
            $app->database->executeStatement('create table orders (id int)');
            $app->database->transactional(static fn () => $app->database->fetchOne('select 1'));
            $app->database->fetchOne('select id from orders where id = ?', [42]);
        });
        $app->database->beginTransaction();
        $app->database->beginTransaction();
        $app->database->rollBack();
        $app->database->rollBack();
    };

    $this->visit('/orders/42');

    expect($this->frames()->details()->rows('label'))
        ->toBe([['create table orders (id int)'], ['select ?'], ['select id from orders where id = ?']]);
    $entry = $this->frames()->entries()->sole();
    expect($entry->int('query_us'))->toBeBetween(1, $entry->int('duration_us'));
});

it('reads the text of a query as its database does', function (string $key, string $driver, string $label) {
    $this->application()->work = function () use ($key, $driver): void {
        /** @var array{memory: true, driver?: 'mysqli', driverClass?: class-string<Driver>} $parameters */
        $parameters = ['memory' => true, $key => $driver];
        // MySQL takes a text between double quotes for a value, the others for the name of a column.
        new QueryMiddleware($this->tracker())->wrap(new Driver)->connect($parameters)->query('select "id" from (select 1 as id)');
    };

    $this->visit('/orders/42');

    expect($this->frames()->details()->rows('label'))->toBe([[$label]]);
})->with([
    ['driver', 'pdo_mysql', 'select ? from (select ? as id)'],
    ['driver', 'mysqli', 'select ? from (select ? as id)'],
    ['driverClass', Doctrine\DBAL\Driver\PDO\MySQL\Driver::class, 'select ? from (select ? as id)'],
    ['driver', 'pdo_pgsql', 'select "id" from (select ? as id)'],
    ['driver', 'pdo_sqlite', 'select "id" from (select ? as id)'],
    ['driver', 'pdo_sqlsrv', 'select "id" from (select ? as id)'],
    ['driverClass', Doctrine\DBAL\Driver\PDO\PgSQL\Driver::class, 'select "id" from (select ? as id)'],
]);

it('leaves the driver as it is when nothing is recorded', function () {
    $this->start(['VEILLE_SOCKET' => '']);
    $driver = new Driver;

    expect(new QueryMiddleware($this->tracker())->wrap($driver))->toBe($driver);
});
