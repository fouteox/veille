<?php

declare(strict_types=1);

use Veille\Transport;

// Sends without Laravel, to choose the size: a first send larger than the buffer, or a small one.
require dirname(__DIR__, 4).'/vendor/autoload.php';

$transport = new Transport((string) getenv('SOCKET'), fpmPersistent: true, name: 'Shop');
echo json_encode($transport->send(isset($_GET['cut']) ? str_repeat('x', 16 << 20) : 'next'));
