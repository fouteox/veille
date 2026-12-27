<?php

declare(strict_types=1);

namespace Veille\Symfony\Recorders;

use ReflectionProperty;
use Symfony\Component\DependencyInjection\ParameterBag\ContainerBagInterface;
use Symfony\Component\Security\Core\Authentication\Token\Storage\TokenStorage;
use Symfony\Component\Security\Core\Authentication\Token\Storage\TokenStorageInterface;
use Throwable;
use Veille\Recorders\UserFingerprint;

/** The user of the request, if the application has loaded it. */
final readonly class CurrentUser
{
    /** @param ?TokenStorageInterface $tokens the one that does not mark the session as used, null without the security bundle */
    public function __construct(private ContainerBagInterface $parameters, private ?TokenStorageInterface $tokens) {}

    /** @return int 0 when there is none, or when nothing asked who it is */
    public function fingerprint(): int
    {
        try {
            $user = $this->tokens === null || self::isUnread($this->tokens) ? null : $this->tokens->getToken()?->getUser();
            // Symfony refuses to read an empty secret.
            $key = $user === null ? null : $this->parameters->get('kernel.secret');

            return $user === null || ! is_string($key) ? 0 : UserFingerprint::of($user, $user->getUserIdentifier(), $key);
        } catch (Throwable) {
            return 0;
        }
    }

    /** A lazy firewall reads the session and the database at the first question. Veille must not be the one that asks. */
    private static function isUnread(TokenStorageInterface $tokens): bool
    {
        return $tokens instanceof TokenStorage && new ReflectionProperty(TokenStorage::class, 'initializer')->getValue($tokens) !== null;
    }
}
