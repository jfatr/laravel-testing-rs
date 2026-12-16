<?php
declare(strict_types=1);

use App\FeatureFlags\Item\ItemVariants;
use App\FeatureFlags\Remittance\CompanyDirectDebitRemittances;
use App\Models\User;
use Illuminate\Support\Facades\Event;
use Laravel\Pennant\Events\FeatureUpdated;
use Laravel\Pennant\Feature;

// Pennant's array store belongs to one PHP process. Replay explicit
// per-user updates only, without turning them into global definitions.
final class UserFeatures
{
    private const FLAGS=[ItemVariants::class, CompanyDirectDebitRemittances::class];

    public static function record(string $directory): void
    {
        Event::listen(FeatureUpdated::class, static function (FeatureUpdated $update) use ($directory): void {
            if (config('pennant.default')!=='array') return;
            if (!$update->scope instanceof User || !in_array($update->feature,self::FLAGS,true)) return;
            $key=$update->scope->getKey();
            if (!is_bool($update->value) || !$update->scope->exists || $key===null) {
                throw new RuntimeException('Expected a boolean feature on a persisted fixture user');
            }
            $line=json_encode([$update->feature,$key,$update->value],JSON_THROW_ON_ERROR)."\n";
            if (file_put_contents($directory.'/user-features.jsonl',$line,FILE_APPEND|LOCK_EX)!==strlen($line)) {
                throw new RuntimeException('Cannot share scoped browser feature');
            }
        });
    }

    public static function restore(string $directory): void
    {
        $path=$directory.'/user-features.jsonl';
        if (!is_file($path)) return;
        $stream=fopen($path,'rb');
        if (!$stream) throw new RuntimeException('Cannot read scoped browser features');
        try {
            if (!flock($stream,LOCK_SH)) throw new RuntimeException('Cannot lock scoped browser features');
            while (($line=fgets($stream))!==false) {
                [$feature,$key,$value]=json_decode($line,true,flags:JSON_THROW_ON_ERROR);
                if (!in_array($feature,self::FLAGS,true) || !(is_int($key) || is_string($key)) || !is_bool($value)) {
                    throw new RuntimeException('Unknown scoped browser feature');
                }
                Feature::for(User::query()->findOrFail($key))->activate($feature,$value);
            }
        } finally {
            fclose($stream);
        }
    }
}
