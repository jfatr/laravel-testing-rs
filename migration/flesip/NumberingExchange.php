<?php
declare(strict_types=1);

use App\Models\NumberingSequence;
use App\Services\NumberingSequence\NumberingSequenceCounterService;
use Tests\Support\Fakes\NumberingSequence\FakeNumberingSequenceCounterService as Counter;

// Only IDs and scalar observations cross the boundary. Model instances
// and the formatter stay in their own Laravel application.
final class NumberingExchange
{
    private ?Counter $counter=null;
    private ?string $snapshot=null;
    private readonly string $path;

    public function __construct(string $directory)
    {
        $this->path=$directory.'/numbering.json';
    }

    private function field(string $name): ReflectionProperty
    {
        return new ReflectionProperty(Counter::class,$name);
    }

    private function save(Counter $counter): void
    {
        $sequence=$this->field('resolvedSequence')->getValue($counter);
        if ($sequence!==null && (!$sequence instanceof NumberingSequence || !$sequence->getKey())) {
            throw new RuntimeException('Expected a persisted numbering fixture');
        }
        $calls=[];
        foreach ($this->field('generateCalls')->getValue($counter) as $call) {
            $calls[]=[$call['numberingSequence']->getKey(),$call['documentDate'],$call['assignedNumber']];
        }
        $data=[$sequence?->getKey(),$this->field('sequenceCounter')->getValue($counter),$calls];
        $json=json_encode($data,JSON_THROW_ON_ERROR);
        if (file_put_contents($this->path.'.new',$json)!==strlen($json) ||
            !rename($this->path.'.new',$this->path)) throw new RuntimeException('Cannot publish numbering state');
        $this->snapshot=$json;
    }

    private function restore(Counter $counter): void
    {
        $json=file_get_contents($this->path);
        if ($counter===$this->counter && $json===$this->snapshot) return;
        [$id,$next,$calls]=json_decode($json,true,flags:JSON_THROW_ON_ERROR);
        // Draft billing swaps in the fake without a default sequence. Preserve
        // that state so the fake itself rejects resolution if ever requested.
        $sequence=$id===null ? null : NumberingSequence::query()->findOrFail($id);
        if ($sequence) $counter->withNumberingSequence($sequence);
        else $this->field('resolvedSequence')->setValue($counter,null);
        $counter->withInitialCounter($next);
        $history=[];
        foreach ($calls as [$key,$date,$number]) {
            $history[]=['numberingSequence'=>$key===$id ? $sequence : NumberingSequence::query()->findOrFail($key),
                'documentDate'=>$date,'assignedNumber'=>$number];
        }
        $this->field('generateCalls')->setValue($counter,$history);
        $this->snapshot=$json;
    }

    public function publish(mixed $result): void
    {
        if (!$result instanceof Counter) return;
        if ($this->counter && $this->counter!==$result) throw new RuntimeException('Multiple numbering fixtures in a single case');
        $this->save($result);
        $this->counter=$result;
    }

    /** @return resource */
    private function lock(int $mode)
    {
        $lock=fopen($this->path.'.lock','c+');
        if (!$lock || !flock($lock,$mode)) throw new RuntimeException('Cannot lock numbering fixture');
        return $lock;
    }

    public function refresh(): void
    {
        if (!$this->counter) return;
        // A sale may already be visible in the database while the HTTP
        // process is still preparing its response and counter snapshot.
        $lock=$this->lock(LOCK_SH);
        try {
            $this->restore($this->counter);
        } finally {
            fclose($lock);
        }
    }

    public function request(Closure $handle): mixed
    {
        if (!is_file($this->path)) return $handle();
        $lock=$this->lock(LOCK_EX);
        try {
            $counter=new Counter;
            $this->restore($counter);
            app()->instance(NumberingSequenceCounterService::class,$counter);
            $response=$handle();
            $this->save($counter);
            return $response;
        } finally {
            fclose($lock);
        }
    }
}
