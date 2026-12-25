<?php

declare(strict_types=1);

namespace Veille\Entries;

/** What an event describes. The numbers are those of protocol/v1.json. */
enum EntryKind: int
{
    case Request = 1;
    case Job = 2;
    case Command = 3;
    case Query = 4;
    case Http = 5;
    case Task = 6;
    /** One of the last lines of the log before an error. */
    case Log = 7;
    /** A line of the log, sent whatever happens to its entry. */
    case Line = 8;
}
