<?php
use Illuminate\Support\Facades\{DB,Event,Mail,Queue,Route};
use Stancl\Tenancy\{Events,Listeners};
use Stancl\Tenancy\Bootstrappers\DatabaseTenancyBootstrapper;

class LabTenant extends Stancl\Tenancy\Database\Models\Tenant implements Stancl\Tenancy\Database\Contracts\TenantWithDatabase {
    use Stancl\Tenancy\Database\Concerns\HasDatabase;
}
final class ReceiptIssued {}
$prefix=getenv('LAB_PREFIX');
if (!preg_match('/^lab_[a-f0-9]{16}_$/D',$prefix)) throw new RuntimeException('Invalid lab prefix');
config([
    'database.default'=>'central',
    'database.connections.central'=>[
        'driver'=>getenv('LAB_DRIVER'),'host'=>'127.0.0.1','port'=>getenv('LAB_PORT'),
        'database'=>$prefix.'central','username'=>getenv('LAB_USER'),'password'=>getenv('LAB_PASSWORD'),
    ],
    'tenancy.models.tenant'=>LabTenant::class,
    'tenancy.bootstrappers'=>[DatabaseTenancyBootstrapper::class],
    'tenancy.database.central_connection'=>'central',
    'tenancy.database.prefix'=>$prefix,
    'tenancy.database.suffix'=>'',
]);
if (getenv('LAB_DRIVER')==='sqlite') {
    Stancl\Tenancy\Database\TenantDatabaseManagers\SQLiteDatabaseManager::$path=getenv('LAB_SLOT');
    config(['database.connections.central.database'=>getenv('LAB_SLOT').'/'.$prefix.'central']);
}
Event::listen(Events\TenancyInitialized::class,Listeners\BootstrapTenancy::class);
Event::listen(Events\TenancyEnded::class,Listeners\RevertToCentralContext::class);
file_put_contents(getenv('LARAVEL_TEST_POOL_DIR').'/boots', "boot\n",FILE_APPEND|LOCK_EX);

function actualDatabase() {
    if(getenv("LAB_DRIVER")==="sqlite") return basename(DB::selectOne("PRAGMA database_list")->file,".sqlite");
    return DB::selectOne(getenv('LAB_DRIVER')==='pgsql'?'select current_database() as db':'select database() as db')->db;
}
function assertCentral($prefix) {
    if (tenancy()->initialized || tenant()!==null || DB::getDefaultConnection()!=='central' ||
        actualDatabase()!==$prefix.'central') throw new RuntimeException('Central context missing');
}
$labHandler=function(string $tenant,string $action) use($prefix) {
    if (!in_array($tenant,['A','B'],true)) abort(404);
    assertCentral($prefix);
    $key=strtolower($tenant);
    $case=app('bench.case');
    try {
        tenancy()->initialize($key);
        if (!(tenant() instanceof LabTenant) || tenant('id')!==$key || DB::getDefaultConnection()!=='tenant' || actualDatabase()!==$prefix.$key)
            throw new RuntimeException('Wrong tenant database');
        if ($action==='form') return response('<form method="post" action="/lab/A/write"><button>Issue</button></form>');
        $rows=fn()=>getenv('LAB_R8')?DB::table('receipts'):DB::table('receipts')->where('case_id',$case);
        $inspect=getenv('LAB_R8') && in_array($action,['inspect','exercise'],true);
        if ($inspect) $action=$action==='exercise'?'write':'read';
        if ($action==='fail' || $action==='write') {
            try {
                DB::transaction(function() use ($case,$action) {
                    DB::table('receipts')->insert(getenv('LAB_R8')?['id'=>1,'owner'=>tenant('id')]:['case_id'=>$case,'owner'=>tenant('id')]);
                    if ($action==='fail') throw new DomainException('rollback');
                });
            } catch (DomainException $e) {
                if ($e->getMessage()!=='rollback' || DB::transactionLevel()!==0 || $rows()->count()!==0) throw $e;
                return response('rolled back',422);
            }
            Mail::to('demo@example.org')->send(new Receipt);
            Mail::to('demo@example.org')->queue(new Receipt);
            Queue::push(new GeneratePdf);
            Event::dispatch(new ReceiptIssued);
        } elseif ($action!=='read') abort(404);
        if ($rows()->where('owner','<>',$key)->exists()) throw new RuntimeException('Foreign owner');
        if ($inspect) {
            $snapshot=labSnapshot($tenant,$action==='write',$rows()->count());
            $snapshot['events']=Event::dispatched(ReceiptIssued::class)->count();
            return response()->json($snapshot);
        }
        return response($tenant.':'.$rows()->count());
    } finally {
        tenancy()->end();
        assertCentral($prefix);
    }
};
Route::match(['GET','POST'],'/lab/{tenant}/{action}',$labHandler);
if (getenv('LAB_R8')) Route::post('/api/contract',fn()=>$labHandler('A','exercise'));
