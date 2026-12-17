<?php
declare(strict_types=1);

use App\Data\AiChat\AiChatSettingsData;
use App\Jobs\AiChat\AiChatProcessMessageJob;

final class ChatFixture
{
    private const SOURCE='tests/Browser/Taxi/AiChat/AiChatEndpointsTest.php';

    // Only the daily limit belongs to the test's cross-process contract.
    public static function publish(string $directory): void
    {
        if (getenv('FLESIP_TEST_SOURCE')!==self::SOURCE) return;
        $limit=app(AiChatSettingsData::class)->dailyMessageLimit;
        $json=json_encode($limit,JSON_THROW_ON_ERROR);
        if (file_put_contents($directory.'/chat-limit.json',$json,LOCK_EX)!==strlen($json)) {
            throw new RuntimeException('Cannot publish the chat fixture limit');
        }
    }

    public static function restore(string $directory): void
    {
        if (getenv('FLESIP_TEST_SOURCE')!==self::SOURCE) return;
        $file=$directory.'/chat-limit.json';
        if (is_file($file)) {
            $limit=json_decode(file_get_contents($file),true,flags:JSON_THROW_ON_ERROR);
            if (!is_int($limit)) throw new RuntimeException('Expected an integer chat limit');
            app()->instance(AiChatSettingsData::class,app(AiChatSettingsData::class)->with(dailyMessageLimit:$limit));
        }

        // Match the CLI's synthetic provider only when the bridge has installed
        // both fakes. Never copy provider settings from the host.
        $file=$directory.'/browser.json';
        $plan=is_file($file) ? json_decode(file_get_contents($file),true,flags:JSON_THROW_ON_ERROR) : [];
        if (($plan['http'] ?? false) && in_array(AiChatProcessMessageJob::class,$plan['bus'] ?? [],true)) {
            config([
                'ai-services.providers.anthropic.subscription_tokens'=>[],
                'ai-services.providers.anthropic.api_key'=>'browser-fixture-only',
                'ai-services.providers.anthropic.cli.binary'=>'',
            ]);
        }
    }
}
