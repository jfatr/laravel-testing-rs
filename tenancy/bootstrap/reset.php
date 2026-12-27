<?php
use Illuminate\Support\Facades\{DB,Cache,Storage};
function slotRedis(): ?Redis {
    if (!$port=(int)getenv('LAB_REDIS')) return null;
    $r=new Redis;
    $r->connect('127.0.0.1',$port,2);
    $id=basename(dirname(config('session.files')));
    if (!preg_match('/^case-[a-zA-Z0-9_-]+$/D',$id)) throw new RuntimeException('Invalid Redis lease');
    $r->setOption(Redis::OPT_PREFIX, $id.':');
    return $r;
}
function beginCase(string $dir): void {
    // Single request at a time per slot. State on disk survives Octane recycling.
    if (!is_file("$dir/initialized")) {
        if (is_file("$dir/starting") || !touch("$dir/starting")) {
            throw new RuntimeException('Incomplete case setup');
        }
        TestingBridge\WorkerSetup::begin(basename($dir));
        $driver=getenv('LAB_DRIVER');
        $prefix=getenv('LAB_PREFIX');
        foreach (['central','a','b'] as $name) {
            $db=$prefix.$name.(($driver==='sqlite' && $name!=='central')?'.sqlite':'');
            $pdo=$driver==='sqlite'?new PDO('sqlite:'.getenv('LAB_SLOT').'/'.$db):new PDO("$driver:host=127.0.0.1;port=".intval(getenv('LAB_PORT')).";dbname=$db",getenv('LAB_USER'),getenv('LAB_PASSWORD'));
            $pdo->beginTransaction();
            if ($name==='central') {
                $pdo->exec("DELETE FROM tenants");
                $pdo->exec("INSERT INTO tenants VALUES ('a','{}'),('b','{}')");
            } else {
                $pdo->exec("DELETE FROM receipts");
            }
            $pdo->commit();
        }
        if(!touch("$dir/initialized")) throw new RuntimeException('case initialization');
    }
    config(['filesystems.disks.lab'=>['driver'=>'local','root'=>"$dir/files",'throw'=>true],
        'cache.stores.lab'=>['driver'=>'file','path'=>"$dir/cache"],
        'session.files'=>"$dir/sessions"]);
    if (!is_dir("$dir/sessions")) mkdir("$dir/sessions",0700,true);
    Storage::forgetDisk('lab');
    Cache::forgetDriver('lab');
}

final class ReceiptNotice extends Illuminate\Notifications\Notification {
    public function via($notifiable) {return ['mail'];}
}
// A real Laravel session store and disk live in the per-lease directory.
function labSnapshot(string $tenant, bool $write, int $count): array {
    $dir=config('session.files');
    $session=new Illuminate\Session\Store('lab',new Illuminate\Session\FileSessionHandler(new Illuminate\Filesystem\Filesystem,$dir,60),hash('sha1',$tenant));
    $session->start();
    $disk=Storage::disk('lab');
    $cache=Cache::store('lab');
    $redis=slotRedis();
    $key="receipt-$tenant";
    $notify=Illuminate\Support\Facades\Notification::fake();
    $recipient=(new Illuminate\Notifications\AnonymousNotifiable)->route('mail','user@example.org');
    $http=new Illuminate\Http\Client\Factory;
    $http->preventStrayRequests();
    $http->fake(['https://billing.test/issue'=>$http->response(['ok'=>true],201)]);
    $user=new Illuminate\Auth\GenericUser(['id'=>17]);
    $guard=new Illuminate\Auth\RequestGuard(fn()=> $session->get('user')===17?$user:null,request());
    $clock=Illuminate\Support\Carbon::class;
    try {
        if ($write) {
            $clock::setTestNow('2030-01-02 12:00:00 UTC');
            $session->put('user',17);
            $disk->put("$key.txt",'issued');
            $cache->put($key,'issued',3600);
            $redis?->setex($key,3600,'issued');
            $notify->send($recipient,new ReceiptNotice);
            if ($http->post('https://billing.test/issue')->status()!==201) abort(500);
        }
        $session->save();
        return [
            'seeded'=>DB::table('reference_data')->where('id', 42)->count() === 1,
            'setup_once'=>file_get_contents(dirname($dir).'/callback') === getenv('TEST_TOKEN')."\n",
            'tenant'=>$tenant,'rows'=>$count,'file'=>$disk->exists("$key.txt"),
            'cache'=>$cache->get($key),'session'=>$session->get('user'),
            'redis'=>$redis ? ($redis->get($key) ?: null) : 'disabled',
            'auth'=>$guard->id(),'notification'=>$notify->sent($recipient,ReceiptNotice::class)->count(),
            'http'=>$http->recorded(fn($req)=>$req->url()==='https://billing.test/issue' && $req->method()==='POST')->count(),
            'clock'=>$clock::hasTestNow()?now()->utc()->toIso8601String():null,
        ];
    } finally {
        $clock::setTestNow();
    }
}
