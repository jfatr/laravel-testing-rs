<?php
use Illuminate\Foundation\Application;
use Illuminate\Support\Facades\{Route,Mail,Queue};
use Composer\InstalledVersions;
use Illuminate\Foundation\Configuration\Middleware;

require_once __DIR__.'/../../php/src/RecordedMail.php';

class Receipt extends Illuminate\Mail\Mailable {}
class GeneratePdf {}
final class Observe {
    public function handle($request, Closure $next) {
        if (!app()->environment('testing')) abort(403);
        if ($request->is('ready')) {
            if (InstalledVersions::getPrettyVersion('stancl/tenancy')!=='dev-master'
                || InstalledVersions::getReference('stancl/tenancy')!==getenv('LAB_STANCL_REF')) {
                return response('Unexpected Stancl version', 500);
            }
            return response()->json([
                'stancl'=>InstalledVersions::getPrettyVersion('stancl/tenancy'),
                'stancl_ref'=>InstalledVersions::getReference('stancl/tenancy'),
                'php'=>PHP_VERSION,'opcache'=>(opcache_get_status(false)['opcache_enabled']??false),'sapi'=>PHP_SAPI,'laravel'=>app()->version()]);
        }
        $root = getenv('LARAVEL_TEST_POOL_DIR');
        $id = $request->header('x-laravel-test-case', '');
        if (!$root || !preg_match('/^case-[a-zA-Z0-9_-]+$/D',$id)) return response('Inactive',409);
        $path = null;
        foreach(getenv('LAB_R8') ? [getenv('LAB_SLOT').'/active'] : glob($root.'/*/active') as $marker) {
            if (@file_get_contents($marker)===$id) {
                $path=dirname($marker).'/'.$id.'/effects.jsonl';
                break;
            }
        }
        if (!$path || !is_file($path)) return response('Inactive',409);
        if(getenv('LAB_R8')) beginCase(dirname($path));
        if(app()->bound('bench.case')) return response('Previous scoped state',500);
        app()->instance('bench.case',$id);
        app('bench.case');
        app()->forgetInstance('mail.manager');
        app()->forgetInstance('queue');
        Mail::clearResolvedInstance('mail.manager');
        Queue::clearResolvedInstance('queue');
        $mail=new TestingBridge\RecordedMail(app('mail.manager'));
        Mail::swap($mail);
        $queue=Queue::fake();
        $lab = getenv('OCTANE_LAB')==='1' && $request->is('lab/*','api/contract');
        if ($lab) {

            $response=Illuminate\Support\Facades\Event::fakeFor(function() use($next,$request,&$events){
                $result=$next($request);
                $events=array_map('count', Illuminate\Support\Facades\Event::dispatchedEvents());
                return $result;
            },[ReceiptIssued::class]);
        } else {
            $response=$next($request);
        }
        $row=$mail->counts();
        $row['status']=$response->getStatusCode();
        $row['pushed']=(object) array_map('count', $queue->pushedJobs());
        if ($lab) $row['dispatched']=[ReceiptIssued::class=>$events[ReceiptIssued::class]??0];
        if(!file_put_contents($path,json_encode($row, JSON_THROW_ON_ERROR)."\n",FILE_APPEND|LOCK_EX)) abort(500);
        return $response;
    }
}
return Application::configure(basePath:dirname(__DIR__))
  ->withExceptions(fn($exceptions)=>null)
  ->withMiddleware(fn(Middleware $m)=>$m->prepend(Observe::class))
  ->withRouting(using:function(){
    if(getenv('LAB_R8')) require __DIR__.'/reset.php';
    if (getenv('OCTANE_LAB')==='1') require __DIR__.'/isolation.php';
    Route::get('/',fn()=>response('<button onclick="document.getElementById(&quot;result&quot;).textContent=&quot;Button Pressed&quot;">Submit</button><div id="result"></div><a href="/about">About Us</a><form method="post" action="/api/issue"><button>Issue</button></form>'));
    Route::get('/about',fn()=>response('About Page'));
    Route::post('/api/issue',function(){
      Mail::to('demo@example.org')->send(new Receipt);
      Mail::to('demo@example.org')->queue(new Receipt);
      Queue::push(new GeneratePdf);
      return response('Issued');
    });
  })->create();
