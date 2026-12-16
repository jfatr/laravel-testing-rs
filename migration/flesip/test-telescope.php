<?php
declare(strict_types=1);

use App\Enums\Telescope\TelescopeEntryTypeEnum as Entry;
use Tests\Browser\Support\PlatformGovernance\TelescopeSeeding;

require $argv[1].'/vendor/autoload.php';
require __DIR__.'/TelescopeFixture.php';
$app=new Illuminate\Foundation\Application;
$app->instance('config',new Illuminate\Config\Repository(['telescope'=>['enabled'=>false,'watchers'=>[]]]));
if (isset($argv[2])) {
    TelescopeFixture::restore($argv[2]);
    foreach (Entry::cases() as $type) {
        if (config('telescope.watchers')[$type->watcherClass()]!==in_array($type,[Entry::EXCEPTION,Entry::DUMP],true)) {
            throw new RuntimeException('Unexpected watcher');
        }
    }
    if (!config('telescope.enabled')) throw new RuntimeException('Missing Telescope config');
    exit;
}
$directory=sys_get_temp_dir().'/telescope-'.bin2hex(random_bytes(8));
mkdir($directory,0700);
try {
    $fixture=new TelescopeFixture($directory);
    $fixture->publish();
    if (is_file($directory.'/telescope.json')) throw new RuntimeException('Unexpected fixture activation');
    TelescopeSeeding::captureOnlyFor([Entry::EXCEPTION,Entry::DUMP]);
    $fixture->publish();
    $process=proc_open([PHP_BINARY,__FILE__,$argv[1],$directory],[],$pipes);
    if (proc_close($process)!==0) throw new RuntimeException('Telescope restoration failed');
    echo "Verified the two selected Telescope watchers in a new Laravel process\n";
} finally {
    if (is_file($directory.'/telescope.json')) unlink($directory.'/telescope.json');
    rmdir($directory);
}
