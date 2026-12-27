<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use RuntimeException;

/** The configuration of the Symfony application gives it the status 503. */
final class Unavailable extends RuntimeException {}
