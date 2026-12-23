<?php

declare(strict_types=1);

use Illuminate\Support\Facades\Route;
use Illuminate\Support\Sleep;
use Workbench\App\Jobs\ConfirmOrder;
use Workbench\App\Support\Canary;
use Workbench\App\Support\Database;

// A small shop, whose screens are easy to check: a query each, some errors, a slow report.

Route::get('/orders/{id}', function () {
    Database::read('id', 1);
    dispatch_sync(new ConfirmOrder);

    return 'ok';
});
Route::get('/payments/{id}', function () {
    Database::read('id', 1);
    throw new RuntimeException('Payment failed: password='.Canary::VALUE);
});
Route::get('/inventory/{id}', function () {
    Database::read('id', 1);
    throw new LogicException('Order unavailable: token='.Canary::VALUE);
});
Route::get('/reports/{id}', function () {
    Database::read('id', 1);
    Sleep::for(1050)->milliseconds();

    return 'ok';
});
foreach (['products', 'customers', 'invoices'] as $list) {
    Route::get("/$list/{id}", function () {
        Database::read('id', 1);

        return 'ok';
    });
}
