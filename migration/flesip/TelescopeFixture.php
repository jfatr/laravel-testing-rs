<?php
declare(strict_types=1);

use App\Enums\Telescope\TelescopeEntryTypeEnum;
use Tests\Browser\Support\PlatformGovernance\TelescopeSeeding;

// The seeder changes the Laravel config after signing in. Send only the
// selected enum names, never the application's full Telescope config.
final class TelescopeFixture
{
    private array $initial;
    private string $path;

    public function __construct(string $directory)
    {
        $this->initial=config('telescope.watchers',[]);
        $this->path=$directory.'/telescope.json';
    }

    public function publish(): void
    {
        $watchers=config('telescope.watchers',[]);
        if (!config('telescope.enabled') || $watchers===$this->initial) return;
        $enabled=[];
        foreach (TelescopeEntryTypeEnum::cases() as $type) {
            $flag=$watchers[$type->watcherClass()] ?? null;
            if (!is_bool($flag)) return;
            if ($flag) $enabled[]=$type->name;
        }
        $json=json_encode($enabled,JSON_THROW_ON_ERROR);
        if (file_put_contents($this->path.'.new',$json)!==strlen($json) ||
            !rename($this->path.'.new',$this->path)) throw new RuntimeException('Cannot share Telescope fixture');
        $this->initial=$watchers;
    }

    public static function restore(string $directory): void
    {
        $file=$directory.'/telescope.json';
        if (!is_file($file)) return;
        $enabled=json_decode(file_get_contents($file),true,flags:JSON_THROW_ON_ERROR);
        $types=array_filter(TelescopeEntryTypeEnum::cases(),static fn($type)=>in_array($type->name,$enabled,true));
        if (count($types)!==count($enabled)) throw new RuntimeException('Invalid Telescope fixture');
        TelescopeSeeding::captureOnlyFor(array_values($types));
    }
}
