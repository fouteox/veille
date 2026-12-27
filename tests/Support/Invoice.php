<?php

declare(strict_types=1);

namespace Veille\Tests\Support;

use Symfony\Component\Messenger\Attribute\AsMessage;

#[AsMessage('async')]
final readonly class Invoice
{
    public function __construct(public string $customer) {}
}
