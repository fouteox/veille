<?php

declare(strict_types=1);

namespace Workbench\App\Console;

use Orchestra\Testbench\Foundation\Console\Kernel as ConsoleKernel;

/** By default, Testbench throws the exceptions of the commands, whose exit code is then lost. */
final class Kernel extends ConsoleKernel {}
