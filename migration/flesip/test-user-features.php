<?php
declare(strict_types=1);

use App\FeatureFlags\Bank\TpvBankOnboarding;
use App\FeatureFlags\Item\ItemVariants;
use App\FeatureFlags\Remittance\CompanyDirectDebitRemittances;
use App\Models\User;
use Laravel\Pennant\Feature;

require getcwd().'/vendor/autoload.php';
$app=require getcwd().'/bootstrap/app.php';
$app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
// Propagate uncaught fixture failures to the runner, including child processes.
// Laravel's console handler can render an exception and still exit successfully.
restore_exception_handler();
require __DIR__.'/guard.php';
require __DIR__.'/UserFeatures.php';
$directory=dirname(getenv('FLESIP_TEST_PGDATA'));
if (isset($argv[1])) {
    UserFeatures::restore($directory);
    $first=User::query()->findOrFail($argv[1]);
    $second=User::query()->findOrFail($argv[2]);
    foreach ([$first,$second] as $i=>$user) {
        if (Feature::for($user)->active(ItemVariants::class)!==($i===0 && $argv[3]==='on') ||
            Feature::for($user)->active(CompanyDirectDebitRemittances::class)!==($i===1)) {
            throw new RuntimeException('Unexpected user feature state');
        }
    }
    exit;
}
$first=User::factory()->create(['email'=>'first@example.test']);
$second=User::factory()->create(['email'=>'second@example.test']);
UserFeatures::record($directory);
Feature::for($second)->activate(CompanyDirectDebitRemittances::class);
foreach (['on','off'] as $state) {
    Feature::for($first)->activate(ItemVariants::class,$state==='on');
    $child=proc_open([PHP_BINARY,__FILE__,$first->getKey(),$second->getKey(),$state],[],$pipes);
    if (!$child || proc_close($child)!==0) throw new RuntimeException('Feature check failed');
}
echo "Verified per-user activation, isolation and deactivation across PHP processes\n";

// Exercise the real support helper and its global function from tests/Pest.php.
// The HTTP side should only receive the constant defined by the fixture.
require __DIR__.'/HelperFeatures.php';
require $directory.'/role-helpers.php';
$plan=$directory.'/features.jsonl';
HelperFeatures::publish($directory);
if (file_exists($plan)) throw new RuntimeException('Unexpected global flags before TPV setup');
Tests\Browser\Support\Tpv\TpvSeeding::enableTpvOnboarding();
HelperFeatures::publish($directory);
$flags=array_map(static fn(string $line): array=>json_decode($line,true,flags:JSON_THROW_ON_ERROR),
    file($plan,FILE_IGNORE_NEW_LINES));
if ($flags!==[[TpvBankOnboarding::class,true]]) throw new RuntimeException('Unexpected TPV feature plan');
echo "Verified TPV seeding publishes only the requested global feature\n";
