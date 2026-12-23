<?php

declare(strict_types=1);

use Composer\Autoload\ClassLoader;
use Illuminate\Contracts\Debug\ExceptionHandler;
use Illuminate\Foundation\Application;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Route;
use Illuminate\Support\Facades\View;
use Laravel\Octane\ApplicationFactory;
use Laravel\Octane\RequestContext;
use Laravel\Octane\Testing\Fakes\FakeClient;
use Laravel\Octane\Testing\Fakes\FakeWorker;

// A worker of Octane, without its server: the application of the current folder boots once, then serves the
// requests given as arguments, with the routes of the workbench.

// What the commands and the scripts of Octane do.
$_SERVER['LARAVEL_OCTANE'] = '1';
$_ENV['APP_RUNNING_IN_CONSOLE'] = false;
require getcwd().'/vendor/autoload.php';
$workbench = dirname(__DIR__, 2).'/workbench';
$loader = new ClassLoader;
$loader->addPsr4('Workbench\App\\', "$workbench/app");
$loader->register();

$worker = new FakeWorker(new ApplicationFactory((string) getcwd()), new FakeClient([]));
$worker->boot();
if (Application::getInstance()->resolved(ExceptionHandler::class)) {
    // Each request of PHP-FPM would pay for it too.
    throw new LogicException('Veille created the exception handler before Laravel');
}
View::addLocation("$workbench/resources/views");
Route::middleware('web')->group("$workbench/routes/web.php");
foreach (array_slice($argv ?? [], 1) as $argument) {
    [$method, $uri] = explode(' ', $argument);
    // The request arrived 50 ms earlier.
    $request = Request::create($uri, $method, server: ['REQUEST_TIME_FLOAT' => microtime(true) - 0.05]);
    $worker->handle($request, new RequestContext);
}
$worker->terminate();
