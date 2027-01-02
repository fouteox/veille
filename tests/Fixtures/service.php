<?php

declare(strict_types=1);

// The service that the workbench application calls.
$path = $_SERVER['REQUEST_URI'];
if ($path === '/slow') {
    usleep(200_000);
}
if ($path === '/moved') {
    header('Location: /ok', response_code: 302);
}
if ($path === '/broken') {
    http_response_code(503);
}
echo 'the content';
