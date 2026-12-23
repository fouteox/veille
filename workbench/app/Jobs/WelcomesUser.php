<?php

declare(strict_types=1);

namespace Workbench\App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Auth\User;
use Illuminate\Foundation\Queue\Queueable;

final class WelcomesUser implements ShouldQueue
{
    use Queueable;

    public function __construct(public User $user) {}

    public function handle(): void {}
}
