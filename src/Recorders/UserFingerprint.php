<?php

declare(strict_types=1);

namespace Veille\Recorders;

use Illuminate\Auth\AuthManager;
use Throwable;

/**
 * Tells users apart without naming them: 64 bits of a HMAC under the key of the application. Without this
 * key, trying every account number gives nothing.
 */
final class UserFingerprint
{
    /** @return int 0 when there is no user, or when the application has not loaded it */
    public static function current(): int
    {
        try {
            // Octane serves each request with a copy of the application: this one.
            $app = app();
            $auth = $app->resolved('auth') ? $app->make(AuthManager::class) : null;
            $guard = $auth?->hasResolvedGuards() === true ? $auth->guard() : null;
            $user = $guard?->hasUser() === true ? $guard->user() : null;
            $id = $user?->getAuthIdentifier();
            $key = config('app.key');
            if ($user === null || ! is_scalar($id) || ! is_string($key) || $key === '') {
                return 0;
            }

            $fingerprint = unpack('J', hash_hmac('sha256', $user::class.':'.$id, $key, binary: true));

            return is_int($fingerprint[1] ?? null) ? $fingerprint[1] : 0;
        } catch (Throwable) {
            return 0;
        }
    }
}
