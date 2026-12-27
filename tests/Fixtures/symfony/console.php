<?php

declare(strict_types=1);

use Symfony\Bundle\FrameworkBundle\Console\Application;
use Veille\Tests\Support\SymfonyKernel;

require __DIR__.'/../../../vendor/autoload.php';

// The bin/console of an application, for what must have a process of its own.
new Application(new SymfonyKernel((string) getenv('TEST_DIRECTORY')))->run();
