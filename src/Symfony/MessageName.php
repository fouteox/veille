<?php

declare(strict_types=1);

namespace Veille\Symfony;

use Symfony\Component\Console\Messenger\RunCommandMessage;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\Message\RedispatchMessage;
use Symfony\Component\Scheduler\Messenger\ServiceCallMessage;

/** What a message does, without any of its values. */
final class MessageName
{
    public static function of(object $message): string
    {
        return match (true) {
            $message instanceof Envelope => self::of($message->getMessage()),
            $message instanceof RedispatchMessage => self::of($message->envelope),
            // Its arguments may hold a password.
            $message instanceof RunCommandMessage => 'console '.(preg_match('~^\s*+(\w[\w:.-]*+)(?=\s|$)~', $message->input, $match) === 1 ? $match[1] : 'command'),
            $message instanceof ServiceCallMessage => $message->getServiceId().($message->getMethod() === '__invoke' ? '' : '::'.$message->getMethod()),
            default => get_debug_type($message),
        };
    }
}
