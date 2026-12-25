<?php

declare(strict_types=1);

use Composer\InstalledVersions;

return [

    /*
    |--------------------------------------------------------------------------
    | Socket
    |--------------------------------------------------------------------------
    |
    | Where Veille listens. It is found without this setting: the socket of
    | "php artisan veille" if it was ever started here, otherwise
    | /run/veille/events.sock. Empty, nothing is recorded. The same goes for
    | the "testing" environment, unless this setting is there.
    |
    */

    'socket' => env('VEILLE_SOCKET'),

    /*
    |--------------------------------------------------------------------------
    | Persistent PHP-FPM Connection
    |--------------------------------------------------------------------------
    |
    | Keeps the connection to Veille open between two PHP-FPM requests.
    |
    */

    'fpm_persistent' => env('VEILLE_FPM_PERSISTENT', false),

    /*
    |--------------------------------------------------------------------------
    | Sampling
    |--------------------------------------------------------------------------
    |
    | Share of the traces that keep their queries and outgoing requests. All
    | entries are counted, and what fails or takes more than one second keeps
    | its own.
    |
    */

    'sample_percent' => env('VEILLE_SAMPLE_PERCENT', 100),

    /*
    |--------------------------------------------------------------------------
    | Messages
    |--------------------------------------------------------------------------
    |
    | In the message of an error, quoted values, addresses, long numbers and
    | what follows "password:" or "token:" are masked. The rest is not, such
    | as a name without quotes: enable this setting to mask the whole message.
    | The class and the stack remain. The lines of the log before an error are
    | masked in the same way, and this setting sends none of them.
    |
    */

    'mask_messages' => env('VEILLE_MASK_MESSAGES', false),

    /*
    |--------------------------------------------------------------------------
    | Logs
    |--------------------------------------------------------------------------
    |
    | Sends every line of the log to Veille, which can then search them. They
    | are masked like the message of an error, except that numbers up to eight
    | digits stay: they lead to an order or a user. The texts of the context
    | become "?". A name without quotes in a message is sent as it is.
    |
    */

    'logs' => env('VEILLE_LOGS', false),

    /*
    |--------------------------------------------------------------------------
    | Application
    |--------------------------------------------------------------------------
    |
    | Veille shows each application apart, by its name: by default, APP_NAME.
    | Two applications with the same name are shown as one.
    |
    */

    'app_name' => env('VEILLE_APP_NAME'),

    /*
    |--------------------------------------------------------------------------
    | Origin
    |--------------------------------------------------------------------------
    |
    | Shown with each entry: the name of this server, by default that of the
    | machine, and the deployed version, by default the Git commit seen by the
    | last "composer install". Empty, there is no version.
    |
    */

    'server_name' => env('VEILLE_SERVER_NAME'),

    'release' => env('VEILLE_RELEASE', substr(InstalledVersions::getRootPackage()['reference'] ?? '', 0, 12)),

    /*
    |--------------------------------------------------------------------------
    | Binary
    |--------------------------------------------------------------------------
    |
    | Path of a binary that you compiled, instead of the one downloaded by
    | "php artisan veille". The settings are given to it as they are, and
    | nothing else of the environment is.
    |
    */

    'binary' => env('VEILLE_BINARY'),

    'settings' => [
        'VEILLE_PASSWORD' => env('VEILLE_PASSWORD'),
        'VEILLE_LISTEN' => env('VEILLE_LISTEN'),
        'VEILLE_RELAY_LISTEN' => env('VEILLE_RELAY_LISTEN'),
        'VEILLE_RETENTION_DAYS' => env('VEILLE_RETENTION_DAYS'),
        'VEILLE_PUBLIC_URL' => env('VEILLE_PUBLIC_URL'),
        'VEILLE_ALERT_WEBHOOK' => env('VEILLE_ALERT_WEBHOOK'),
        'VEILLE_ALERT_EMAIL' => env('VEILLE_ALERT_EMAIL'),
        'VEILLE_ALERT_FROM' => env('VEILLE_ALERT_FROM'),
        'VEILLE_ALERT_SMTP' => env('VEILLE_ALERT_SMTP'),
        'VEILLE_HEARTBEAT_URL' => env('VEILLE_HEARTBEAT_URL'),
        'VEILLE_REPOSITORY' => env('VEILLE_REPOSITORY'),
        'VEILLE_SERVER' => env('VEILLE_SERVER'),
        'VEILLE_KEY' => env('VEILLE_KEY'),
        'VEILLE_CA' => env('VEILLE_CA'),
        'VEILLE_CA_KEY' => env('VEILLE_CA_KEY'),
        'VEILLE_ASSISTANT_KEY' => env('VEILLE_ASSISTANT_KEY'),
    ],

];
