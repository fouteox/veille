<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use Illuminate\Support\Collection;
use Veille\Entries\EntryKind;

/** @extends Collection<int, Frame> */
final class Frames extends Collection
{
    /** The entries of this kind, or of any kind. */
    public function entries(?EntryKind $kind = null): self
    {
        return $this->filter(static fn (Frame $frame): bool => $frame->isEntry($kind))->values();
    }

    /** The details of this kind, or of any kind. */
    public function details(?EntryKind $kind = null): self
    {
        return $this->filter(static fn (Frame $frame): bool => $frame->isDetail($kind))->values();
    }

    public function schedule(): Frame
    {
        return $this->filter(static fn (Frame $frame): bool => $frame->isSchedule())->sole();
    }

    /** The details of this entry. */
    public function of(Frame $entry): self
    {
        return $this->details()->filter(static fn (Frame $detail): bool => $detail->id('entry_id') === $entry->id('entry_id'))->values();
    }

    /**
     * The values of these fields in each frame.
     *
     * @return list<list<mixed>>
     */
    public function rows(string ...$fields): array
    {
        return array_map(static fn (Frame $frame): array => $frame->get(...$fields), array_values($this->all()));
    }

    /** @return array<string, string> text of each query or host, which comes only with its first detail in an entry */
    public function labels(): array
    {
        $labels = [];
        foreach ($this->details() as $detail) {
            if ($detail->text('label') !== '') {
                $labels[$detail->id('key')] = $detail->text('label');
            }
        }

        return $labels;
    }
}
