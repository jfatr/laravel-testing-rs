<?php
declare(strict_types=1);

use App\Data\AiChat\AiChatSettingsData;
use App\Jobs\AiChat\AiChatProcessMessageJob;

require $argv[1].'/vendor/autoload.php';
require __DIR__.'/ChatFixture.php';
$app=new Illuminate\Foundation\Application;
$app->instance('config',new Illuminate\Config\Repository());
$source='tests/Browser/Taxi/AiChat/AiChatEndpointsTest.php';
if (isset($argv[2])) {
    $directory=$argv[2];
    $settings=new AiChatSettingsData(dailyMessageLimit:12,maxToolIterations:7);
    $app->instance(AiChatSettingsData::class,$settings);
    putenv('FLESIP_TEST_SOURCE=tests/Browser/UnrelatedTest.php');
    ChatFixture::restore($directory);
    if (app(AiChatSettingsData::class)!==$settings) throw new RuntimeException('Unexpected fixture scope');
    putenv('FLESIP_TEST_SOURCE='.$source);
    foreach ([[false,true],[true,false],[true,true]] as [$http,$job]) {
        $plan=['http'=>$http,'bus'=>$job ? [AiChatProcessMessageJob::class] : []];
        file_put_contents($directory.'/browser.json',json_encode($plan,JSON_THROW_ON_ERROR));
        ChatFixture::restore($directory);
        $current=app(AiChatSettingsData::class);
        if ($current->dailyMessageLimit!==0 || $current->maxToolIterations!==7) {
            throw new RuntimeException('Expected only the zero daily limit to cross the process boundary');
        }
        if (config()->has('ai-services.providers.anthropic')!==($http && $job)) {
            throw new RuntimeException('The chat provider requires both isolated fakes');
        }
    }
    exit;
}
$directory=sys_get_temp_dir().'/chat-'.bin2hex(random_bytes(8));
mkdir($directory,0700);
try {
    putenv('FLESIP_TEST_SOURCE='.$source);
    $app->instance(AiChatSettingsData::class,new AiChatSettingsData(dailyMessageLimit:0,maxToolIterations:9));
    ChatFixture::publish($directory);
    if (file_get_contents($directory.'/chat-limit.json')!=='0') throw new RuntimeException('Unexpected chat fixture data');
    $worker=proc_open([PHP_BINARY,__FILE__,$argv[1],$directory],[], $pipes);
    if (!$worker || proc_close($worker)!==0) throw new RuntimeException('Chat fixture failed');
    echo "Verified isolated daily limit and mock-only provider across Laravel processes\n";
} finally {
    foreach (glob($directory.'/*') as $file) unlink($file);
    rmdir($directory);
}
