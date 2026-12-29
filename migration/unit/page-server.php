<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Contracts\Http\Kernel;
use Illuminate\Http\Request;
use Illuminate\Http\UploadedFile;
use Illuminate\Support\Facades\Facade;

// The HTTP server of a browser case, in the process of the case, as Pest Browser has it: the requests of
// the page reach the application of the test, with its fakes, its user, its clock and its open transaction.
// It listens on the loopback only and answers while the test waits for the browser, one request at a time.
final class PageServer
{
    private mixed $socket;
    private array $clients=[]; // id => [stream, what it sent so far]
    private ?string $assets=null; // the origin of the assets before it was this server's
    public readonly string $url;
    private ?\Throwable $failure=null; // the last exception of a request

    // What the application threw, for the message of a check that failed.
    public function failure(): string
    {
        return $this->failure ? "\nThe application threw ".$this->failure::class.': '.$this->failure->getMessage() : '';
    }

    // After withoutExceptionHandling(), a test fails with the exception of the request, as in Pest.
    public function raise(): void
    {
        if ($failure=$this->unhandled()) throw $failure;
    }

    public function unhandled(): ?\Throwable
    {
        return $this->failure && \app(\Illuminate\Contracts\Debug\ExceptionHandler::class) instanceof
            \Illuminate\Foundation\Testing\Concerns\WithoutExceptionHandlingHandler ? $this->failure : null;
    }

    public function __construct(private readonly object $test)
    {
        $socket=stream_socket_server('tcp://127.0.0.1:0',$code,$message);
        if (!$socket) throw new \RuntimeException("Cannot serve the application: $message");
        stream_set_blocking($socket,false);
        $this->socket=$socket;
        $this->url='http://'.stream_socket_get_name($socket,false);
        \config(['cors.paths'=>['*']]);
        $urls=\app('url');
        $this->assets=rtrim($urls->asset(''),'/');
        $urls->forceScheme('http');
        $this->own();
    }

    // What the application generates points at this server: route(), asset() and config('app.url').
    private function own(?string $host=null): void
    {
        // The page of another host of the project has the links of that host, as in Pest.
        $url=$host!==null && preg_match('/^[a-z0-9._-]+(?::\d+)?$/Di',$host) ? "http://$host" : $this->url;
        \config(['app.url'=>$url]);
        $urls=\app('url');
        $urls->setRequest(Request::create($url));
        $urls->useOrigin($url);
        $urls->useAssetOrigin($url);
    }

    // Answer the page until $stream has something to read.
    public function serveUntil(mixed $stream,float $seconds): bool
    {
        $end=microtime(true)+$seconds;
        while (($left=$end-microtime(true))>0) {
            $read=[$stream,$this->socket,...array_column($this->clients,0)];
            $write=$except=null;
            if (@stream_select($read,$write,$except,(int)$left,(int)(fmod($left,1)*1e6))===false) continue;
            foreach ($read as $ready) {
                if ($ready===$stream) continue;
                if ($ready===$this->socket) {
                    if ($client=@stream_socket_accept($this->socket,0)) {
                        stream_set_blocking($client,false);
                        $this->clients[(int)$client]=[$client,''];
                    }
                } else $this->receive((int)$ready);
            }
            if (in_array($stream,$read,true)) return true;
        }
        return false;
    }

    private function receive(int $id): void
    {
        [$client,$buffer]=$this->clients[$id];
        $data=fread($client,1<<20);
        if ($data===false || ($data==='' && feof($client))) {
            $this->close($id);
            return;
        }
        $this->clients[$id][1]=$buffer.$data;
        while (isset($this->clients[$id]) && ($request=$this->next($id))!==null) {
            [$method,$target,$headers,$body]=$request;
            try {
                $answer=$this->answer($method,$target,$headers,$body);
            } catch (\Throwable $error) {
                $this->failure=$error;
                fwrite(STDERR,"$method $target: $error\n");
                $answer=[500,['content-type'=>['text/plain']],'The application did not answer'];
            }
            $this->write($id,$method,$answer,strtolower($headers['connection'] ?? '')==='close');
        }
    }

    // The first whole request that a client has sent: method, target, headers by lower-case name and body.
    private function next(int $id): ?array
    {
        $buffer=$this->clients[$id][1];
        $end=strpos($buffer,"\r\n\r\n");
        if ($end===false) return null;
        $lines=explode("\r\n",substr($buffer,0,$end));
        if (!preg_match('~^([A-Z]+) (\S+) HTTP/1\.[01]$~D',array_shift($lines),$start)) {
            $this->close($id);
            return null;
        }
        $headers=[];
        foreach ($lines as $line) {
            [$name,$value]=array_pad(explode(':',$line,2),2,'');
            $name=strtolower($name);
            $headers[$name]=isset($headers[$name]) ? $headers[$name].($name==='cookie' ? '; ' : ', ').trim($value) : trim($value);
        }
        $offset=$end+4;
        if (strtolower($headers['transfer-encoding'] ?? '')==='chunked') {
            $body='';
            while (true) {
                $line=strpos($buffer,"\r\n",$offset);
                if ($line===false) return null;
                $size=hexdec(strtok(substr($buffer,$offset,$line-$offset),';') ?: '0');
                if (strlen($buffer)<$line+4+$size) return null;
                $body.=substr($buffer,$line+2,$size);
                $offset=$line+4+$size;
                if ($size===0) break;
            }
        } else {
            $size=(int)($headers['content-length'] ?? 0);
            if (strlen($buffer)<$offset+$size) return null;
            $body=substr($buffer,$offset,$size);
            $offset+=$size;
        }
        $this->clients[$id][1]=substr($buffer,$offset);
        return [$start[1],$start[2],$headers,$body];
    }

    private function write(int $id,string $method,array $answer,bool $close): void
    {
        [$status,$headers,$body]=$answer;
        $text="HTTP/1.1 $status ".(\Symfony\Component\HttpFoundation\Response::$statusTexts[$status] ?? 'Unknown')."\r\n";
        foreach ($headers as $name=>$values) {
            if (in_array(strtolower((string)$name),['transfer-encoding','content-length','connection'],true)) continue;
            foreach ((array)$values as $value) $text.="$name: $value\r\n";
        }
        $empty=$status<200 || $status===204 || $status===304;
        if (!$empty) $text.='content-length: '.strlen($body)."\r\n";
        $text.='connection: '.($close ? 'close' : 'keep-alive')."\r\n\r\n".($empty || $method==='HEAD' ? '' : $body);
        $client=$this->clients[$id][0];
        stream_set_blocking($client,true);
        for ($sent=0;$sent<strlen($text);$sent+=$written) {
            $written=@fwrite($client,substr($text,$sent,1<<20));
            // The page left, or cancelled the request.
            if (!$written) {
                $this->close($id);
                return;
            }
        }
        stream_set_blocking($client,false);
        if ($close) $this->close($id);
    }

    private function close(int $id): void
    {
        fclose($this->clients[$id][0]);
        unset($this->clients[$id]);
    }

    public function stop(): void
    {
        foreach (array_keys($this->clients) as $id) $this->close($id);
        if (is_resource($this->socket)) fclose($this->socket);
    }

    private function answer(string $method,string $target,array $headers,string $body): array
    {
        self::forgetStatics();
        $path=parse_url($target,PHP_URL_PATH) ?: '/';
        $file=\public_path($path);
        if ($path!=='/' && !str_contains($path,'..') && is_file($file)) return $this->asset($file);
        $this->own($headers['host'] ?? null);
        $parameters=$files=$uploads=[];
        $type=$headers['content-type'] ?? '';
        if ($method!=='GET' && str_starts_with(strtolower($type),'application/x-www-form-urlencoded')) parse_str($body,$parameters);
        elseif ($method!=='GET' && preg_match('~^multipart/form-data;.*boundary="?([^";]+)"?~i',$type,$boundary))
            [$parameters,$files,$uploads]=self::multipart($body,$boundary[1]);
        $cookies=[];
        foreach (array_filter(explode(';',$headers['cookie'] ?? ''),trim(...)) as $cookie) {
            [$name,$value]=array_pad(explode('=',trim($cookie),2),2,'');
            $cookies[$name]=urldecode($value);
        }
        // Those that the test gave with withCookie() and withServerVariables().
        [$own,$server]=(function (): array {
            return [method_exists($this,'prepareCookiesForRequest') ? $this->prepareCookiesForRequest() : [],
                property_exists($this,'serverVariables') ? $this->serverVariables : []];
        })->call($this->test);
        $created=\Symfony\Component\HttpFoundation\Request::create($this->url.$target,$method,$parameters,[...$cookies,...$own],$files,$server,$body);
        $created->headers->add($headers);
        $debug=\config('app.debug');
        // The application serves one request after another. A queued cookie and a scoped service are of one request.
        if (\app()->bound('cookie')) \app('cookie')->flushQueuedCookies();
        $scoped=self::scoped();
        try {
            $kernel=\app(Kernel::class);
            try {
                \config(['app.debug'=>false]);
                $response=$kernel->handle($request=Request::createFromBase($created));
            } finally {
                \config(['app.debug'=>$debug]);
            }
            $content=$response->getContent();
            if ($content===false) $content=self::streamed($response);
            $kernel->terminate($request,$response);
            if (($response->exception ?? null) instanceof \Throwable) $this->failure=$response->exception;
        } finally {
            foreach ($uploads as $upload) if (is_file($upload)) unlink($upload);
            $new=array_filter(self::scoped(),static fn($instance,$name)=>($scoped[$name] ?? null)!==$instance,ARRAY_FILTER_USE_BOTH);
            foreach (array_keys($new) as $name) \app()->forgetInstance($name);
            if ($new) Facade::clearResolvedInstances();
        }
        return [$response->getStatusCode(),$response->headers->all(),$content];
    }

    // Livewire, Inertia and Ziggy remember what they already gave to a page, and a new request is another page.
    private static function forgetStatics(): void
    {
        $resolved=static fn(string $class,string $method): bool => class_exists($class) && \app()->resolved($class) && method_exists($class,$method);
        if ($resolved($livewire='Livewire\LivewireManager','flushState')) \app($livewire)->flushState();
        if ($resolved($inertia='Inertia\ResponseFactory','flushShared')) \app($inertia)->flushShared();
        if (class_exists($ziggy='Tighten\Ziggy\BladeRouteGenerator')) $ziggy::$generated=false;
    }

    private static function streamed(object $response): string
    {
        $content='';
        $keep=static function (string $part) use (&$content): string {
            $content.=$part;
            return '';
        };
        $level=ob_get_level();
        try {
            // The callback of the response may close a buffer or two.
            for ($i=0;$i<3;++$i) ob_start($keep);
            $response->sendContent();
        } finally {
            while (ob_get_level()>$level) ob_end_flush();
        }
        return $content;
    }

    // The instances of what the application binds with scoped().
    private static function scoped(): array
    {
        return (function (): array {
            return array_intersect_key($this->instances,array_flip(array_filter($this->scopedInstances ?? [],is_string(...))));
        })->call(\app());
    }

    private function asset(string $file): array
    {
        $type=(new \Symfony\Component\Mime\MimeTypes)->getMimeTypes(pathinfo($file,PATHINFO_EXTENSION))[0] ?? 'application/octet-stream';
        $content=(string)file_get_contents($file);
        // A build can hold the origin it was made for.
        if (str_ends_with($file,'.js')) {
            if ($this->assets) $content=str_replace($this->assets,$this->url,$content);
            $content=(string)preg_replace('~https?://localhost(?::\d+)?~',$this->url,$content);
        }
        return [200,['content-type'=>[$type]],$content];
    }

    private static function multipart(string $body,string $boundary): array
    {
        $fields='';
        $files=$paths=[];
        foreach (explode("--$boundary",$body) as $part) {
            $part=ltrim($part,"\r\n");
            if ($part==='' || str_starts_with($part,'--')) continue;
            [$head,$content]=array_pad(explode("\r\n\r\n",$part,2),2,'');
            if (str_ends_with($content,"\r\n")) $content=substr($content,0,-2);
            if (!preg_match('/;\s*name="([^"]*)"/',$head,$name)) continue;
            if (!preg_match('/filename="([^"]*)"/',$head,$original)) {
                // Parsed as a query, so that items[] and a[b] nest as they do in PHP.
                $fields.='&'.rawurlencode($name[1]).'='.rawurlencode($content);
                continue;
            }
            $paths[]=$path=(string)tempnam(sys_get_temp_dir(),'page-upload-');
            file_put_contents($path,$content);
            $type=preg_match('/Content-Type:\s*([^\r\n]+)/i',$head,$found) ? trim($found[1]) : null;
            // No file of the form is a file of no name: PHP gives the error of an empty field.
            $file=$original[1]==='' ? null : new UploadedFile($path,$original[1],$type,null,true);
            if ($file) self::place($files,$name[1],$file);
        }
        parse_str(ltrim($fields,'&'),$parameters);
        return [$parameters,$files,$paths];
    }

    private static function place(array &$files,string $name,UploadedFile $file): void
    {
        preg_match_all('/\[([^\]]*)\]/',$name,$keys);
        $target=&$files[strtok($name,'[')];
        foreach ($keys[1] as $key) {
            if (!is_array($target)) $target=[];
            if ($key==='') $target=&$target[];
            else $target=&$target[$key];
        }
        $target=$file;
    }
}
