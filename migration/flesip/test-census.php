<?php
declare(strict_types=1);

require $argv[1].'/vendor/autoload.php';
$octaneStream=$reuseSession=true;
require dirname(__DIR__).'/unit/adapter.php';
require __DIR__.'/CensusExchange.php';

$app=new Illuminate\Container\Container;
if (isset($argv[2])) {
    $exchange=new CensusExchange($argv[2]);
    $fake=$exchange->attach($app);
    $answer=$app->make(App\Services\ExternalApi\Aeat\AeatNifValidationService::class)
        ->validateNifAgainstAeatCensusForCaller([['nif'=>$argv[3]]]);
    if (($answer[$argv[3]]['validationStatus'] ?? null)!=='identified') throw new RuntimeException('Wrong fake response');
    $exchange->record($fake);
    exit;
}
$directory=sys_get_temp_dir().'/census-'.bin2hex(random_bytes(8));
mkdir($directory,0700);
try {
    $exchange=new CensusExchange($directory);
    $empty=$exchange->attach($app);
    $exchange->publish($empty);
    if (is_file($directory.'/census.jsonl')) throw new RuntimeException('Unexpected fixture activation');
    touch($directory.'/census.jsonl');
    $client=$exchange->attach($app);
    unlink($directory.'/census.jsonl');
    $exchange->publish($client);
    foreach (['fixture-a','fixture-b'] as $name) {
        $process=proc_open([PHP_BINARY,__FILE__,$argv[1],$directory,$name],[],$pipes);
        if (proc_close($process)!==0) throw new RuntimeException('Census fixture failed');
        $exchange->refresh();
        $exchange->publish($client);
        $exchange->refresh();
    }
    if ($client->recordedCalls()!==[[['nif'=>'fixture-a']],[['nif'=>'fixture-b']]]) {
        throw new RuntimeException('Unexpected census call order or duplicate');
    }
    echo "Verified local VeriFactu census calls in separate Laravel containers\n";
} finally {
    if (is_file($directory.'/census.jsonl')) unlink($directory.'/census.jsonl');
    rmdir($directory);
}
