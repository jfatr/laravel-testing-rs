<?php
declare(strict_types=1);

use App\Enums\General\GeneralBooleanChoiceEnum;
use Tests\Support\Fakes\StandardFulfillment\FakeFaceClient;

// Only the synthetic reply and the fake's public submission log cross the
// process boundary. Credentials and the service container stay local.
final class FaceExchange implements PestRustUnit\BrowserFixtureSync
{
    private ?FakeFaceClient $client=null;
    private int $received=0;

    public function __construct(private readonly string $directory) {}

    public function afterService(mixed $result): void
    {
        if (!$result instanceof FakeFaceClient) return;
        $this->client=$result;
        $reply=PestRustUnit\fakeField($result,'nextResult');
        if (!$reply) return;
        $data=$reply->accepted===GeneralBooleanChoiceEnum::YES
            ? ['accept',$reply->registryNumber]
            : ['reject',$reply->resultCode,$reply->resultDescription];
        $path=$this->directory.'/face-reply.json';
        if (file_put_contents($path.'.new',json_encode($data,JSON_THROW_ON_ERROR))===false ||
            !rename($path.'.new',$path)) throw new RuntimeException('Cannot write fake FACe reply');
    }

    public function beforeService(): void
    {
        if (!$this->client) return;
        $path=$this->directory.'/face-submissions.jsonl';
        if (!is_file($path)) return;
        $stream=fopen($path,'rb');
        if (!$stream) throw new RuntimeException('Cannot open fake FACe log');
        try {
            if (!flock($stream,LOCK_SH) || fseek($stream,$this->received)!==0) throw new RuntimeException('Cannot read fake FACe log');
            while (($line=fgets($stream))!==false) {
                $this->client->submissions[]=json_decode($line,true,flags:JSON_THROW_ON_ERROR);
                $this->received+=strlen($line);
            }
        } finally {
            fclose($stream);
        }
    }
}
