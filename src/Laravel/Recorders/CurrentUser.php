<?php

declare(strict_types=1);

namespace Veille\Laravel\Recorders;

use Illuminate\Auth\AuthManager;
use Throwable;
use Veille\Recorders\UserFingerprint;

/** The user that the application has loaded. */
final class CurrentUser
{
    /** @return int 0 when there is no user, or when the application has not loaded it */
    public static function fingerprint(): int
    {
        try {
            // Octane serves each request with a copy of the application: this one.
            $app = app();
            $auth = $app->resolved('auth') ? $app->make(AuthManager::class) : null;
            $guard = $auth?->hasResolvedGuards() === true ? $auth->guard() : null;
            $user = $guard?->hasUser() === true ? $guard->user() : null;
            $id = $user?->getAuthIdentifier();
            $key = config('app.key');

            return $user !== null && is_scalar($id) && is_string($key) ? UserFingerprint::of($user, (string) $id, $key) : 0;
        } catch (Throwable) {
            return 0;
        }
    }
}
