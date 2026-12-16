<?php
declare(strict_types=1);

use App\Models\NumberingSequence;
use App\Services\NumberingSequence\NumberingSequenceCounterService;
use Tests\Support\Fakes\NumberingSequence\FakeNumberingSequenceCounterService as Counter;

require getcwd().'/vendor/autoload.php';
$app=require getcwd().'/bootstrap/app.php';
$app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
// Propagate uncaught fixture failures to the runner, including child processes.
// Laravel's console handler can render an exception and still exit successfully.
restore_exception_handler();
require __DIR__.'/guard.php';
require __DIR__.'/NumberingExchange.php';
$exchange=new NumberingExchange(dirname(getenv('FLESIP_TEST_PGDATA')));
if (isset($argv[1])) {
    $exchange->request(static function () use ($argv): void {
        $counter=app(NumberingSequenceCounterService::class);
        if (!$counter instanceof Counter) throw new RuntimeException('Missing numbering fixture');
        $default=(new ReflectionProperty(Counter::class,'resolvedSequence'))->getValue($counter);
        if (($argv[2] ?? '')==='unset' ? $default!==null : $default?->getKey()!==$argv[1]) {
            throw new RuntimeException('Numbering default did not match the CLI');
        }
        $sequence=NumberingSequence::query()->findOrFail($argv[1]);
        $counter->generateNextSequenceNumber($sequence,'2026-02-01');
        if (($argv[2] ?? '')==='in-flight') {
            fwrite(STDOUT,"generated\n");
            fflush(STDOUT);
            usleep(300000);
        }
    });
    exit;
}
$sequence=NumberingSequence::factory()->create();
$fake=new Counter;
$exchange->publish($fake);
$worker=proc_open([PHP_BINARY,__FILE__,$sequence->getKey(),'unset'],[],$pipes);
if (!$worker || proc_close($worker)!==0) throw new RuntimeException('Unconfigured counter request failed');
$exchange->refresh();
$history=(new ReflectionProperty(Counter::class,'generateCalls'))->getValue($fake);
if (count($history)!==1 || !$history[0]['numberingSequence']->is($sequence)) {
    throw new RuntimeException('Missing history without a default sequence');
}
$fake->withNumberingSequence($sequence)->withInitialCounter(41);
$exchange->publish($fake);
foreach ([41,42] as $expected) {
    $worker=proc_open([PHP_BINARY,__FILE__,$sequence->getKey()],[], $pipes);
    if (!$worker || proc_close($worker)!==0) throw new RuntimeException('Numbering request failed');
    $exchange->refresh();
    $exchange->refresh();
    $history=(new ReflectionProperty(Counter::class,'generateCalls'))->getValue($fake);
    if (count($history)!==$expected-39 || end($history)['assignedNumber']!==$expected ||
        end($history)['documentDate']!=='2026-02-01' || !end($history)['numberingSequence']->is($sequence)) {
        throw new RuntimeException('Unexpected numbering history');
    }
}
// A browser may observe the sale in the database while the HTTP kernel
// still has the updated counter in memory. Refresh during that interval.
$worker=proc_open([PHP_BINARY,__FILE__,$sequence->getKey(),'in-flight'],[1=>['pipe','w']],$pipes);
if (!$worker || fgets($pipes[1])!=="generated\n") throw new RuntimeException('Request did not reach numbering');
fclose($pipes[1]);
$exchange->refresh();
if (proc_close($worker)!==0) throw new RuntimeException('Concurrent numbering request failed');
$history=(new ReflectionProperty(Counter::class,'generateCalls'))->getValue($fake);
if (count($history)!==4 || end($history)['assignedNumber']!==43) {
    throw new RuntimeException('Stale numbering history while a request was finishing');
}
echo "Verified unconfigured, configured and concurrent numbering requests with their CLI history\n";
