<?php

declare(strict_types=1);

use Veille\Entries\Entry;
use Veille\Laravel\Console\BinaryCommand;
use Veille\Laravel\Recorders\ExceptionRecorder;
use Veille\Masking\ErrorReport;
use Veille\Masking\LogMasker;
use Veille\Masking\StackFormatter;

// Veille reads the stack to tell where an error or a repeated query comes from.
arch()->preset()->php()->ignoring([Entry::class, ExceptionRecorder::class]);
arch()->preset()->security();

arch('every class is final, unless it is made to be extended')
    ->expect('Veille')->classes()->toBeFinal()->ignoring([BinaryCommand::class, 'Veille\Tests']);

// These only name classes of Laravel, to recognize them.
arch('the core calls nothing of Laravel')
    ->expect(['Veille\Entries', 'Veille\Installation', 'Veille\Masking', 'Veille\Recorders', 'Veille\Transport'])
    ->not->toUse(['Veille\Laravel', 'app', 'config', 'rescue', 'storage_path', 'class_basename', 'Illuminate'])
    ->ignoring([Entry::class, ErrorReport::class, LogMasker::class, StackFormatter::class]);
