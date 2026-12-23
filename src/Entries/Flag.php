<?php

declare(strict_types=1);

namespace Veille\Entries;

/** Bits of the "flags" field of protocol/v1.json. */
final class Flag
{
    public const int KEPT = 1;

    public const int DETAIL = 2;

    public const int EXCEPTION = 4;

    public const int MISSING_DETAILS = 8;

    public const int CUT_TEXT = 16;

    public const int REQUEUED = 32;

    public const int BACKGROUND = 64;

    public const int COUNTED = 128;
}
