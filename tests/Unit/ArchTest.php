<?php

declare(strict_types=1);

use Veille\Console\BinaryCommand;
use Veille\Entries\Entry;
use Veille\Recorders\ExceptionRecorder;

// Veille reads the stack to tell where an error or a repeated query comes from.
arch()->preset()->php()->ignoring([Entry::class, ExceptionRecorder::class]);
arch()->preset()->security();

arch('every class is final, unless it is made to be extended')
    ->expect('Veille')->classes()->toBeFinal()->ignoring([BinaryCommand::class, 'Veille\Tests']);
