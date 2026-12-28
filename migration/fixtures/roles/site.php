<?php
declare(strict_types=1);

// A panel with roles, for a PHP server with several workers. Sessions are files under ROLES_DATA, and a time
// in them says when they end.
$users=['ada@example.test'=>'member','eva@example.test'=>'member','ivo@example.test'=>'editor','root@example.test'=>'admin'];
$path=parse_url($_SERVER['REQUEST_URI'],PHP_URL_PATH);
$file=static fn(string $id): string=>getenv('ROLES_DATA').'/session-'.preg_replace('/\W/','',$id);
$read=static function () use ($file): ?array {
    $id=$_COOKIE['session'] ?? '';
    $session=$id!=='' && is_file($file($id)) ? json_decode((string)file_get_contents($file($id)),true) : null;
    return $session && $session['ends']>time() ? $session : null;
};
$token=$_COOKIE['token'] ?? null;
if (!is_string($token)) setcookie('token',$token=bin2hex(random_bytes(8)),['path'=>'/','samesite'=>'Lax']);
$go=static function (string $to): void { header("Location: $to",true,302); };
$page=static function (string $body): void {
    header('Content-Type: text/html; charset=utf-8');
    echo '<!doctype html><link rel="icon" href="data:,"><title>Panel</title>'.$body;
};
$session=$read();
if ($path==='/login' && $_SERVER['REQUEST_METHOD']==='POST') {
    $input=str_contains($_SERVER['CONTENT_TYPE'] ?? '','json') ? json_decode(file_get_contents('php://input'),true) : $_POST;
    $role=$users[$input['email'] ?? ''] ?? null;
    if (($input['token'] ?? '')!==$token) { http_response_code(419); $page('Expired token'); return; }
    if (!$role || ($input['password'] ?? '')!=='secret') { $go('/login?failed=1'); return; }
    $id=bin2hex(random_bytes(16));
    file_put_contents($file($id),json_encode(['email'=>$input['email'],'role'=>$role,'modules'=>array_filter(explode(',',$input['modules'] ?? '')),'ends'=>time()+600]));
    setcookie('session',$id,['path'=>'/','httponly'=>true,'samesite'=>'Lax']);
    $go('/panel');
} elseif ($path==='/login') {
    $page((isset($_GET['failed']) ? '<p role="alert">These credentials do not match</p>' : '').'<form method="post"><input type="hidden" name="token" value="'.$token.'">'.
        '<label>Email <input id="email" name="email"></label><label>Password <input id="password" name="password" type="password"></label>'.
        '<input name="modules" data-testid="modules"><button>Sign in</button></form>');
} elseif ($path==='/token') {
    header('Content-Type: application/json');
    echo json_encode(['token'=>$token]);
} elseif ($path==='/session') {
    header('Content-Type: application/json');
    if (!$session) http_response_code(401);
    echo json_encode($session ? ['email'=>$session['email'],'kind'=>$session['role'],'modules'=>$session['modules']] : null);
} elseif ($path==='/expire') {
    if ($session) file_put_contents($file($_COOKIE['session']),json_encode(['ends'=>1]+$session));
    $page('<p>Expired</p>');
} elseif ($path==='/open') {
    $page('<p>Open page</p>');
} elseif (!$session) {
    $go('/login');
} elseif ($path==='/admin') {
    if ($session['role']!=='admin') { http_response_code(403); $page('<h1>Forbidden</h1>'); return; }
    $page('<h1>Users</h1><ul><li id="row-1">Ada</li><li id="row-2">Eva</li></ul>');
} else {
    $links=implode('',array_map(static fn($name)=>'<a href="/'.htmlspecialchars($name).'">'.ucfirst($name).'</a> ',$session['modules']));
    $page('<h1>Hello '.htmlspecialchars($session['email']).'</h1><p id="role">'.$session['role'].'</p><nav>'.$links.'</nav><p id="theme"></p>'.
        '<script>localStorage.theme ??= "'.$session['role'].'";document.getElementById("theme").textContent=localStorage.theme</script>');
}
