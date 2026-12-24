<?php

declare(strict_types=1);

// Fills the memory down to the last page, then says whether Veille could still run.

use Illuminate\Container\Container;
use Veille\Recorders\EntryTracker;

// At the first call of a method, PHP reserves room for it according to its length, in blocks of 64 KiB. This
// one asks for almost a whole block, as any method does when the current block is almost full.
$long = str_repeat('never();', 9000);
eval("namespace Veille\Recorders;
final class EntryTracker
{
    public function processEnding(): void
    {
        echo str_starts_with(error_get_last()['message'] ?? '', 'Allowed memory size') ? 'recorded' : 'error replaced';

        return;
        $long
    }
}");
unset($long);
require __DIR__.'/../../vendor/autoload.php';
Container::getInstance()->instance(EntryTracker::class, new ReflectionClass(EntryTracker::class)->newInstance());

// PHP keeps each size apart: the room left in each one depends on the draw.
mt_srand((int) ($argv[1] ?? 0));
$held = new SplFixedArray(400_000);
$count = 0;
// Otherwise PHP would keep the pages freed by the compilation.
gc_mem_caches();
ini_set('memory_limit', (string) (memory_get_usage(true) + (2 << 20)));
foreach ([32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448, 512, 640, 768] as $size) {
    for ($i = mt_rand(0, 90); $i > 0; $i--) {
        $held[$count++] = str_repeat('x', $size - 25);
    }
}
for (; ; $count++) {
    $held[$count] = str_repeat('x', 231);
}
