<?php

declare(strict_types=1);

use Illuminate\Container\Container;
use Veille\Recorders\EntryTracker;

// Loaded by Composer, so before Laravel: shutdown functions run in the order they were registered. Out of
// memory, or once the response has started to leave, that of Laravel fails and prevents the next ones from running.
$reserved = str_repeat('x', 32 << 10);
register_shutdown_function(static function () use (&$reserved): void {
    // When no memory page is free, raising the limit already takes some.
    $reserved = null;
    if (! class_exists(EntryTracker::class, false)) {
        return;
    }
    // Before any call to Veille: the first call of a method may ask for 64 KiB in one block.
    if (str_starts_with(error_get_last()['message'] ?? '', 'Allowed memory size')) {
        // Laravel needs 2 to 8 MiB to report the error and show its page.
        $limit = memory_get_usage(true) + (32 << 20);
        // Beyond this setting of PHP 8.5, a warning would replace the error that Laravel looks for.
        $max = ini_parse_quantity((string) ini_get('max_memory_limit'));
        ini_set('memory_limit', (string) ($max > 0 ? min($max, $limit) : $limit));
    }
    $app = Container::getInstance();
    if ($app->bound(EntryTracker::class)) {
        $app->make(EntryTracker::class)->processEnding();
    }
});
