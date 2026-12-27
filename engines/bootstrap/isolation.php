<?php
use Illuminate\Support\Facades\{DB,Event,Mail,Queue,Route};

final class ReceiptIssued {}
final class TenantContext {
    public static ?string $current = null;
}

file_put_contents(getenv('LARAVEL_TEST_POOL_DIR').'/boots', "boot\n",FILE_APPEND|LOCK_EX);

Route::match(['GET','POST'],'/lab/{tenant}/{action}',function(string $tenant,string $action) {
    if (!in_array($tenant,['A','B'],true)) abort(404);
    if (TenantContext::$current !== null || app()->bound('lab.tenant')) abort(500,'stale tenant');
    $dir=request()->attributes->get('lab.dir');
    $path=$dir.'/'.$tenant.'.sqlite';
    if (!is_file($path) && !touch($path)) abort(500);
    TenantContext::$current=$tenant;
    app()->instance('lab.tenant',$tenant);
    try {
        config(['database.connections.lab'=>['driver'=>'sqlite','database'=>$path,'foreign_key_constraints'=>true]]);
        DB::purge('lab');
        $db=DB::connection('lab');
        $db->statement('CREATE TABLE IF NOT EXISTS receipts (owner TEXT, tenant TEXT)');
        if ($db->transactionLevel()!==0) abort(500,'open transaction');
        if ($action==='form') return response('<form method="post" action="/lab/A/write"><button>Issue</button></form>');
        if ($action==='fail' || $action==='write') {
            try {
                $db->transaction(function() use ($db,$action) {
                    $db->table('receipts')->insert(['owner'=>app('bench.case'),'tenant'=>app('lab.tenant')]);
                    if ($action==='fail') throw new DomainException('rollback');
                });
            } catch (DomainException $e) {
                if ($e->getMessage()!=='rollback' || $db->transactionLevel()!==0 || $db->table('receipts')->count()!==0) throw $e;
                return response('rolled back',422);
            }
            Mail::to('demo@example.org')->send(new Receipt);
            Mail::to('demo@example.org')->queue(new Receipt);
            Queue::push(new GeneratePdf);
            Event::dispatch(new ReceiptIssued);
        } elseif ($action!=='read') abort(404);
        foreach ($db->table('receipts')->get() as $row) {
            if ($row->owner!==app('bench.case') || $row->tenant!==TenantContext::$current) abort(500,'foreign data');
        }
        return response(TenantContext::$current.':'.$db->table('receipts')->count());
    } finally {
        DB::purge('lab');
        config(['database.connections.lab'=>null]);
        app()->forgetInstance('lab.tenant');
        TenantContext::$current=null;
    }
});
