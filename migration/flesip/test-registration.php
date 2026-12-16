<?php
declare(strict_types=1);

use App\Enums\ExternalApi\MailManagement\Sendgrid\UserSendgridTemplateEnum as Template;
use App\Services\ExternalApi\MailManagement\MailDispatcherService as Dispatcher;

require $argv[1].'/vendor/autoload.php';
require __DIR__.'/RegistrationMail.php';
$app=new Illuminate\Container\Container;
if (isset($argv[2])) {
    (new RegistrationMail($argv[2]))->attach($app);
    $app->make(Dispatcher::class)->mailDispatcherSend('demo@example.test',Template::from($argv[3]),['sample'=>'unused']);
    exit;
}
$directory=sys_get_temp_dir().'/registration-'.bin2hex(random_bytes(8));
mkdir($directory,0700);
try {
    $fixture=new RegistrationMail($directory);
    $fixture->attach($app);
    if ($app->bound(Dispatcher::class)) throw new RuntimeException('Unexpected registration fixture');
    $mock=Mockery::mock(Dispatcher::class);
    $history=[];
    $mock->shouldReceive('mailDispatcherSend')->andReturnUsing(function ($to,$template) use (&$history) {
        $history[]=$template;
    });
    $fixture->publish($mock);
    $expected=[Template::EMAIL_VERIFICATION,Template::REGISTER_WELCOME];
    foreach ($expected as $template) {
        if (proc_close(proc_open([PHP_BINARY,__FILE__,$argv[1],$directory,$template->value],[],$pipes))!==0) {
            throw new RuntimeException('Registration fixture failed');
        }
        $fixture->refresh();
        $fixture->refresh();
    }
    if ($history!==$expected) throw new RuntimeException('Lost or repeated registration template');
    echo "Verified isolated registration template callbacks in order\n";
} finally {
    if (is_file($directory.'/registration-mail.jsonl')) unlink($directory.'/registration-mail.jsonl');
    rmdir($directory);
}
