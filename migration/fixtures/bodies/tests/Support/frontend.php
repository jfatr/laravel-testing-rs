<?php
// The server of HasFrontend.
$path = parse_url($_SERVER['REQUEST_URI'], PHP_URL_PATH);
if ($path === '/session') {
    setcookie('member', (string) file_get_contents('php://input'));

    return;
}
echo '<!doctype html><link rel="icon" href="data:,"><h1>Front '.htmlspecialchars($path).'</h1><p id="member">'.htmlspecialchars($_COOKIE['member'] ?? 'nobody').'</p>';
