<?php

declare(strict_types=1);

namespace Veille\Recorders;

/**
 * Tells users apart without naming them: 64 bits of a HMAC under the key of the application. Without this
 * key, trying every account number gives nothing.
 */
final class UserFingerprint
{
    /** @return int 0 without a key */
    public static function of(object $user, string $identifier, string $key): int
    {
        if ($key === '') {
            return 0;
        }
        $fingerprint = unpack('J', hash_hmac('sha256', $user::class.':'.$identifier, $key, binary: true));

        return is_int($fingerprint[1] ?? null) ? $fingerprint[1] : 0;
    }
}
