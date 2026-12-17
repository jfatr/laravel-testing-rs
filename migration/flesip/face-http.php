<?php
declare(strict_types=1);

use App\Services\StandardFulfillment\Contracts\FaceClientInterface;
use Tests\Support\Fakes\StandardFulfillment\FakeFaceClient;

// The scenario binds this double in the fixture process. Bind it again
// in each HTTP application before an invoice can request signing material.
$app->instance(App\Services\SecureReference\Contracts\SecretStoreInterface::class,
    new Tests\Support\Fakes\SecureReference\FakeSecretStore);
$face=new FakeFaceClient;
$app->instance(FaceClientInterface::class,$face);
$directory=dirname(getenv('LARAVEL_TEST_EFFECTS'));
if (is_file($directory.'/face-reply.json')) {
    $reply=json_decode(file_get_contents($directory.'/face-reply.json'),true,flags:JSON_THROW_ON_ERROR);
    match ($reply[0]) {
        'accept'=>$face->acceptWithRegistry($reply[1]),
        'reject'=>$face->rejectWith($reply[1],$reply[2]),
        default=>throw new RuntimeException('Invalid fake FACe reply'),
    };
}
register_shutdown_function(static function () use ($face,$directory): void {
    foreach ($face->submissions as $submission) {
        $line=json_encode($submission,JSON_THROW_ON_ERROR)."\n";
        if (file_put_contents($directory.'/face-submissions.jsonl',$line,FILE_APPEND|LOCK_EX)!==strlen($line)) {
            throw new RuntimeException('Cannot record fake FACe submission');
        }
    }
});
