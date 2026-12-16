<?php
declare(strict_types=1);

use App\Services\ExternalApi\Aeat\AeatNifValidationService;
use Tests\Support\Fakes\ExternalApi\FakeAeatNifValidationService;
use Tests\Support\Traits\PreparesVeriFactuTestData;

// Reuse the project's local census resolver. Only requests made after
// the CLI installs it belong to that scenario's call history.
final class CensusExchange
{
    private ?FakeAeatNifValidationService $client=null;
    private int $received=0;
    private string $path;

    public function __construct(string $directory)
    {
        $this->path=$directory.'/census.jsonl';
    }

    public function publish(mixed $result): void
    {
        if (!$result instanceof FakeAeatNifValidationService || $result===$this->client) return;
        $resolver=PestRustUnit\fakeField($result,'responseResolver');
        if (!$resolver instanceof Closure || (new ReflectionFunction($resolver))->getFileName()!==
            (new ReflectionClass(PreparesVeriFactuTestData::class))->getFileName()) return;
        $this->client=$result;
        $this->received=0;
        if (file_put_contents($this->path,'',LOCK_EX)!==0) throw new RuntimeException('Cannot initialize census fixture');
    }

    public function attach(Illuminate\Contracts\Container\Container $app): FakeAeatNifValidationService
    {
        if (!is_file($this->path)) {
            $fake=new FakeAeatNifValidationService;
            $app->instance(AeatNifValidationService::class,$fake);
            return $fake;
        }
        $fixture=new class($app) {
            use PreparesVeriFactuTestData { fakeVeriFactuAeatCensus as public; }
            public function __construct(private Illuminate\Contracts\Container\Container $app) {}
            public function instance(string $name,object $value): void { $this->app->instance($name,$value); }
        };
        return $fixture->fakeVeriFactuAeatCensus();
    }

    public function record(FakeAeatNifValidationService $fake): void
    {
        if (!is_file($this->path)) return;
        foreach ($fake->recordedCalls() as $call) {
            $line=json_encode($call,JSON_THROW_ON_ERROR)."\n";
            if (file_put_contents($this->path,$line,FILE_APPEND|LOCK_EX)!==strlen($line)) {
                throw new RuntimeException('Cannot record census fixture');
            }
        }
    }

    public function refresh(): void
    {
        if (!$this->client) return;
        $stream=fopen($this->path,'rb');
        if (!$stream) throw new RuntimeException('Cannot open census fixture');
        try {
            if (!flock($stream,LOCK_SH) || fseek($stream,$this->received)!==0) {
                throw new RuntimeException('Cannot read census fixture');
            }
            while (($line=fgets($stream))!==false) {
                $this->client->validateNifAgainstAeatCensusForCaller(json_decode($line,true,flags:JSON_THROW_ON_ERROR));
                $this->received+=strlen($line);
            }
        } finally {
            fclose($stream);
        }
    }
}
