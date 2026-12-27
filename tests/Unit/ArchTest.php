<?php

declare(strict_types=1);

use Veille\Entries\Entry;
use Veille\Laravel\Console\BinaryCommand;
use Veille\Laravel\Recorders\ExceptionRecorder;
use Veille\Masking\ErrorReport;
use Veille\Masking\LogMasker;
use Veille\Masking\StackFormatter;
use Veille\Symfony\RoutePaths;

// Veille reads the stack to tell where an error or a repeated query comes from, and Symfony keeps its cache in PHP files.
arch()->preset()->php()->ignoring([Entry::class, ExceptionRecorder::class, RoutePaths::class]);
arch()->preset()->security();

arch('every class is final, unless it is made to be extended')
    ->expect('Veille')->classes()->toBeFinal()->ignoring([BinaryCommand::class, 'Veille\Tests']);

const LARAVEL = ['Veille\Laravel', 'app', 'config', 'rescue', 'storage_path', 'class_basename', 'Illuminate'];

// These only name classes of the frameworks, to recognize them.
arch('the core calls nothing of a framework')
    ->expect(['Veille\Entries', 'Veille\Installation', 'Veille\Masking', 'Veille\Recorders', 'Veille\Transport'])
    ->not->toUse([...LARAVEL, 'Veille\Symfony', 'Symfony', 'Doctrine', 'Monolog'])
    ->ignoring([Entry::class, ErrorReport::class, LogMasker::class, StackFormatter::class]);

arch('a Symfony application does not need Laravel')
    ->expect(['Veille\Symfony', 'Veille\VeilleBundle'])
    ->not->toUse(LARAVEL);
