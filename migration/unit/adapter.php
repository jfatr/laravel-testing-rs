<?php
declare(strict_types=1);

namespace PestRustUnit;

// Optional integration supplied only by the trusted CLI bootstrap. No
// methods or class names are taken from the browser request.
interface BrowserFixtureSync
{
    public function beforeService(): void;
    public function afterService(mixed $result): void;
}

// Handles are local to one process. Retain objects until the case ends.
/** The translation is wrong or out of date: no catch of the test takes it. */
final class Stopped extends \Error {}

final class Registry
{
    public static ?BrowserFixtureSync $browserSync = null;
    public static ?PageServer $server = null;
    public static bool $rustPage = false; // whether Rust drives the page that $server answers
    public static bool $idle = false; // whether a request runs while Rust is not waiting for PHP
    public static array $folderHooks = []; // what uses()->beforeEach()->in() of the project's helper files has, by number
    public static array $leaving = []; // the afterEach() of the folders, until they run
    public static array $snapshots = []; // name => how many this case has compared
    public static ?\Throwable $failure = null; // of $this->fail(), which a test can expect
    public static array $objects = [];
    public static array $environment = [];
    public static array $queryCounts = [];
    public static array $testGlobals = [];
    public static ?\Throwable $fatal = null;

    private static array $iterations = [];

    public static function iterating(\Closure $pull,object $source): \Closure
    {
        self::$iterations[] = [self::handle($pull),self::handle($source)];
        return $pull;
    }

    public static function iterations(): int
    {
        return count(self::$iterations);
    }

    public static function leaveIterations(int $mark): void
    {
        foreach (array_splice(self::$iterations,$mark) as [$pull,$source]) {
            if ((self::$objects[$source] ?? null) instanceof \Generator) unset(self::$objects[$source]);
            unset(self::$objects[$pull]);
        }
    }

    /** What unset() does to an object that no other variable of the test has. $captured: a closure of the test has it. */
    public static function discard(object $value, bool $captured = false): void
    {
        if ($captured && self::$callbacks?->count()) return;
        if (self::releases($value)) unset(self::$objects[self::handle($value)]);
    }

    /** Whether the end of this object does something: it has a destructor or an open file, or an object of its own has. */
    private static function releases(mixed $value, int $depth = 0): bool
    {
        if (is_resource($value)) return true;
        if (is_object($value) && method_exists($value,'__destruct')) return true;
        if ($depth>3 || !is_object($value) && !is_array($value) || $value instanceof \Illuminate\Contracts\Container\Container) return false;
        foreach ((array)$value as $part) if (self::releases($part,$depth+1)) return true;
        return false;
    }

    // Objects with a destructor, by handle, once the test body ended.
    public static array $weak = [];
    // How many closures of the test run now, once its body ended.
    public static ?int $late = null;

    // PHP gives the id of a destroyed object to a new one. The old handle must not reach it.
    public static function handle(object $value): int
    {
        $id = spl_object_id($value);
        while (isset(self::$weak[$id]) && self::$weak[$id]->get()!==$value) $id += 1<<40;
        return $id;
    }

    public static function held(int $id): object
    {
        return self::$objects[$id] ?? (isset(self::$weak[$id])
            ? self::$weak[$id]->get() ?? throw new \RuntimeException('An object with a destructor was destroyed before the teardown used it')
            : throw new \RuntimeException('Unknown handle'));
    }

    // A closure or collection may itself hold the last reference to a pending
    // dispatch. Drop the whole body graph unless a PHP callback can still
    // call Rust with captured handles. The test owns afterEach properties.
    private static array $cleanupHandles = [];

    public static function releaseBody(array $keep = []): void
    {
        // Keep shared afterEach captures through late callbacks, until the second release.
        self::$cleanupHandles = array_fill_keys($keep,true);
        if (self::$callbacks?->count()) {
            self::weaken();
            return;
        }
        if (is_object(self::$context ?? null)) {
            $objects = [self::handle(self::$context)=>self::$context];
            foreach ($keep as $id) $objects[$id] = self::held((int)$id);
            self::$objects = $objects;
        }
    }

    // PHP destroys a local that nothing else holds when the function returns, with the application alive.
    public static function weaken(): void
    {
        self::$late = 0;
        foreach (self::$objects as $id=>$value) {
            if (isset(self::$cleanupHandles[$id]) || !method_exists($value,'__destruct')) continue;
            self::$weak[$id] = \WeakReference::create($value);
            unset(self::$objects[$id]);
        }
    }
    public static mixed $context;
    // The closures of the test that PHP still holds.
    public static ?\WeakMap $callbacks = null;
    public static mixed $input = STDIN;
    public static mixed $output = STDOUT;
}

// Accept only objects created during the current case. Never resolve a
// filename, a caller-supplied key or an external OpenSSL configuration.
final class FixtureCertificates
{
    private static ?\WeakMap $owned = null;
    private static array $exports = [];
    private static array $publicKeys = [];
    private static array $certificates = [];

    private static array $pairs = [];
    private static array $signers = [];

    private static function options(array $options): array
    {
        if (array_diff(array_keys($options),['private_key_type','private_key_bits','curve_name','digest_alg','config','x509_extensions','req_extensions','encrypt_key','string_mask']))
            throw new \Error('Unsupported fixture certificate options');
        return $options;
    }

    // The translator found the text of this key in the test. Never a path, which would read a file.
    public static function written(string $key): string
    {
        if (!preg_match('/^-----BEGIN (?:RSA |EC )?PRIVATE KEY-----\n/',$key)) throw new \Error('Expected a private key in PEM text');
        self::$exports[hash('sha256',$key)] = true;
        return $key;
    }

    private static function owned(mixed $value, string $type): object
    {
        if (!$value instanceof $type || !isset(self::$owned[$value]))
            throw new \Error('Expected a certificate fixture from this case');
        return $value;
    }

    public static function run(string $operation, array $args): mixed
    {
        self::$owned ??= new \WeakMap;
        $output = null;
        switch ($operation) {
            case 'sodium_crypto_sign_keypair':
                $pair=sodium_crypto_sign_keypair();
                self::$pairs[hash('sha256',$pair)]=true;
                return $pair;
            case 'sodium_crypto_sign_publickey':
            case 'sodium_crypto_sign_secretkey':
                if (!isset(self::$pairs[hash('sha256',$args[0])])) throw new \Error('Expected a local signing pair');
                if ($operation==='sodium_crypto_sign_publickey') return sodium_crypto_sign_publickey($args[0]);
                $key=sodium_crypto_sign_secretkey($args[0]);
                self::$signers[hash('sha256',$key)]=true;
                return $key;
            case 'sodium_crypto_sign_detached':
                if (!isset(self::$signers[hash('sha256',$args[1])])) throw new \Error('Expected a local signing fixture');
                return sodium_crypto_sign_detached($args[0],$args[1]);
            case 'openssl_pkcs12_read':
                // It takes the bytes of the bundle, never a path.
                $ok=openssl_pkcs12_read($args[0],$output,$args[1]);
                if ($ok) {
                    self::$certificates[hash('sha256',$output['cert'])]=true;
                    self::$exports[hash('sha256',$output['pkey'])]=true;
                }
                return [$ok,$output];
            case 'openssl_pkey_new':
                $value = openssl_pkey_new(self::options($args[0] ?? []));
                break;
            case 'openssl_csr_new':
                $key = self::owned($args[1],\OpenSSLAsymmetricKey::class);
                $value = openssl_csr_new($args[0],$key,self::options($args[2] ?? []));
                break;
            case 'openssl_csr_sign':
                $request = self::owned($args[0],\OpenSSLCertificateSigningRequest::class);
                $issuer = $args[1]===null ? null : self::owned($args[1],\OpenSSLCertificate::class);
                $key = self::owned($args[2],\OpenSSLAsymmetricKey::class);
                $value = openssl_csr_sign($request,$issuer,$key,$args[3],self::options($args[4] ?? []),$args[5] ?? 0);
                break;
            case 'openssl_pkey_get_private':
                // Only re-import unencrypted material exported by this case.
                if (!is_string($args[0]) || !isset(self::$exports[hash('sha256',$args[0])]))
                    throw new \Error('Expected an exported case fixture');
                $value = openssl_pkey_get_private($args[0]);
                break;
            case 'openssl_pkey_get_details':
                $details = openssl_pkey_get_details(self::owned($args[0],\OpenSSLAsymmetricKey::class));
                if ($details) self::$publicKeys[hash('sha256',$details['key'])] = true;
                return $details;
            case 'openssl_sign':
                if (!in_array($args[2],[OPENSSL_ALGO_SHA256,OPENSSL_ALGO_SHA1],true))
                    throw new \Error('Unsupported test digest');
                $key=$args[1];
                if (!is_string($key) || !isset(self::$exports[hash('sha256',$key)]))
                    $key=self::owned($key,\OpenSSLAsymmetricKey::class);
                $ok=openssl_sign($args[0],$output,$key,$args[2]);
                return [$ok,$output];
            case 'openssl_verify':
                if ($args[3]!==OPENSSL_ALGO_SHA256 || !is_string($args[2]) ||
                    !isset(self::$publicKeys[hash('sha256',$args[2])])) throw new \Error('Expected a case-local public key');
                return openssl_verify($args[0],$args[1],$args[2],OPENSSL_ALGO_SHA256);
            case 'openssl_x509_parse':
                // A certificate in PEM text is public. A path, or anything else, still has to be a fixture.
                if (!is_string($args[0]) || (!str_starts_with($args[0],"-----BEGIN CERTIFICATE-----\n") &&
                    !isset(self::$certificates[hash('sha256',$args[0])])))
                    throw new \Error('Expected a case-local certificate');
                return openssl_x509_parse($args[0],$args[1] ?? true);
            case 'openssl_pkey_export':
                $ok = openssl_pkey_export(self::owned($args[0],\OpenSSLAsymmetricKey::class),$output,$args[1] ?? null);
                if ($ok && !isset($args[1])) self::$exports[hash('sha256',$output)] = true;
                return [$ok,$output];
            case 'openssl_x509_export':
                $ok = openssl_x509_export(self::owned($args[0],\OpenSSLCertificate::class),$output,$args[1] ?? true);
                if ($ok) self::$certificates[hash('sha256',$output)] = true;
                return [$ok,$output];
            case 'openssl_pkcs12_export':
                [$cert,$key,$password]=$args;
                if (!is_string($cert) || !isset(self::$certificates[hash('sha256',$cert)]))
                    $cert=self::owned($cert,\OpenSSLCertificate::class);
                if (!is_string($key) || !isset(self::$exports[hash('sha256',$key)]))
                    $key=self::owned($key,\OpenSSLAsymmetricKey::class);
                $ok=openssl_pkcs12_export($cert,$output,$key,$password);
                return [$ok,$output];
            default:
                throw new \Error('Unknown certificate fixture operation');
        }
        if ($value !== false) self::$owned[$value] = true;
        return $value;
    }

    public static function clear(): void
    {
        self::$owned = null;
        self::$pairs = self::$signers = [];
        self::$exports = self::$certificates = self::$publicKeys = [];
    }
}

// Only loopback fixtures built from this small language are admitted.
// Rebuild the program from parsed nodes, without comments or source text.
final class FixtureChild
{
    private function __construct(private mixed $handle) {}

    private static function program(string $code): string
    {
        if (in_array($code,['echo getmypid();','sleep(60);'],true)) return $code;
        if (strlen($code)>8192) throw new \LogicException('Oversized fixture');
        $parser = (new \PhpParser\ParserFactory)->createForNewestSupportedVersion();
        $tree = $parser->parse('<?php '.$code);
        $visitor = new class extends \PhpParser\NodeVisitorAbstract {
            public int $listeners = 0;
            public function enterNode(\PhpParser\Node $node) {
                $node->setAttributes([]);
                if ($node instanceof \PhpParser\Node\Name && $node->isUnqualified()) return null;
                if ($node instanceof \PhpParser\Node\Expr\ConstFetch &&
                    in_array((string)$node->name,['false','PHP_EOL'],true)) return null;
                if ($node instanceof \PhpParser\Node\Expr\Variable && is_string($node->name) &&
                    preg_match('/^[a-z][A-Za-z0-9]*$/D',$node->name) && $node->name!=='this') return null;
                if ($node instanceof \PhpParser\Node\Expr\FuncCall && $node->name instanceof \PhpParser\Node\Name) {
                    $name = (string)$node->name;
                    $value = $node->args[0]->value ?? null;
                    if ($name==='stream_socket_server' && count($node->args)===1 &&
                        $value instanceof \PhpParser\Node\Scalar\String_ && $value->value==='tcp://127.0.0.1:0' &&
                        ++$this->listeners===1) return null;
                    if (in_array($name,['sleep','usleep'],true) && count($node->args)===1 &&
                        $value instanceof \PhpParser\Node\Scalar\Int_ && $value->value>=0 &&
                        $value->value<=($name==='sleep'?10:10000000)) return null;
                    if ($name==='stream_socket_accept' && count($node->args)===2 &&
                        $node->args[1]->value instanceof \PhpParser\Node\Scalar\Int_ &&
                        $node->args[1]->value->value>=0 && $node->args[1]->value->value<=10) return null;
                    if (in_array($name,['stream_socket_get_name','explode','trim','strtoupper','substr',
                        'fwrite','fgets','fclose','array_pad'],true)) return null;
                }
                if ($node instanceof \PhpParser\Node\Arg && !$node->byRef && !$node->unpack && !$node->name) return null;
                if (in_array($node->getType(),['Stmt_Expression','Stmt_Echo','Stmt_If','Stmt_ElseIf','Stmt_Else',
                    'Stmt_While','Stmt_Break','Stmt_Continue','Expr_Exit','Expr_ErrorSuppress','Expr_Assign',
                    'Expr_AssignOp_Concat','Expr_BinaryOp_Concat','Expr_BinaryOp_BooleanAnd','Expr_BooleanNot',
                    'Expr_BinaryOp_Identical','Expr_BinaryOp_NotIdentical','Expr_List','ArrayItem','Expr_ArrayDimFetch',
                    'Scalar_String','Scalar_Int','Scalar_InterpolatedString','InterpolatedStringPart'],true)) return null;
                throw new \LogicException('Unsupported loopback fixture node '.$node->getType());
            }
        };
        $tree = (new \PhpParser\NodeTraverser($visitor))->traverse($tree);
        if ($visitor->listeners!==1) throw new \LogicException('Expected one loopback listener');
        return (new \PhpParser\PrettyPrinter\Standard)->prettyPrint($tree);
    }

    public static function probe(array $indexed,string $path,string $id,string $log,string $duration,mixed $out): self
    {
        if (!defined('UNIT_PRIVATE_TEMP') || !\app()->environment('testing') ||
            !preg_match('/^[0-9]{1,12}$/D',$id) || !preg_match('/^[1-9][0-9]{0,3}$/D',$duration))
            throw new \LogicException('Expected an isolated testing probe');
        TemporaryFiles::check($log);
        if (is_resource($out) && get_resource_type($out)==='stream') {
            $meta=stream_get_meta_data($out);
            if ($meta['wrapper_type']!=='plainfile' || !str_starts_with($meta['mode'],'a'))
                throw new \LogicException('Expected an append-only probe file');
            TemporaryFiles::check($meta['uri']);
            $output=$out;
        } else {
            TemporaryFiles::check($out);
            $output=['file',$out,'a'];
        }
        $root=realpath(\base_path());
        $file=realpath($path);
        if (!$root || !$file || $file!==$path || !str_starts_with($file,$root.'/tests/Support/') ||
            basename($file)!=='concurrency_probe.php' ||
            ($indexed[substr($file,strlen($root)+1)] ?? null)!==hash_file('sha256',$file))
            throw new \LogicException('Missing or changed concurrency probe');
        $ports=[0=>['file','/dev/null','r'],1=>$output,2=>$output];
        $env=[...getenv(),'CACHE_STORE'=>'redis','APP_ENV'=>'testing'];
        $handle=proc_open([PHP_BINARY,$file,$id,$log,$duration],$ports,$pipes,null,$env);
        if (!is_resource($handle)) throw new \RuntimeException('Cannot start test probe');
        return new self($handle);
    }

    public static function start(string $code,bool $output): array
    {
        if (!defined('UNIT_PRIVATE_TEMP')) throw new \LogicException('Expected private process');
        $none = ['file','/dev/null','w'];
        $ports = [0=>['file','/dev/null','r'],1=>$output?['pipe','w']:$none,2=>$none];
        $limits = ['-n','-d','memory_limit=32M','-d','max_execution_time=15','-d','default_socket_timeout=12'];
        $program = self::program($code);
        $handle = proc_open([PHP_BINARY,...$limits,'-r',$program],$ports,$pipes,UNIT_PRIVATE_TEMP,[]);
        if (!is_resource($handle)) throw new \RuntimeException('Cannot start local fixture');
        if ($output) stream_set_timeout($pipes[1],15);
        return [new self($handle),$pipes];
    }

    public static function checked(self $child): self
    {
        if (!is_resource($child->handle)) throw new \LogicException('Closed fixture process');
        return $child;
    }

    public function status(): array { return proc_get_status($this->handle); }
    public function terminate(): bool { return proc_terminate($this->handle); }
    public function close(): int { return proc_close($this->handle); }
    public function __destruct()
    {
        if (is_resource($this->handle)) {
            proc_terminate($this->handle);
            proc_close($this->handle);
        }
    }
}

// The CLI child inherits the app handles and services the Rust callback
// over the existing pipe. The holder must never use it until the child exits.
function lockRace(\Closure $work,\Illuminate\Database\ConnectionInterface $holder,
    string $session,int $polls,int $delay): bool
{
    if (!defined('UNIT_PRIVATE_TEMP') || !function_exists('pcntl_fork') ||
        !function_exists('posix_kill') || $polls<1 || $delay<1 || $polls*$delay>60_000_000)
        throw new \LogicException('Expected an isolated, bounded database race');
    $pid=pcntl_fork();
    if ($pid<0) throw new \RuntimeException('Cannot start database rival');
    if ($pid===0) {
        try {
            $work();
        } catch (\Throwable $error) {
            fwrite(STDERR,"Database rival failed: ".$error::class."\n");
            exit(1);
        }
        // Never run the holder's connection shutdown handlers in the rival.
        posix_kill(getmypid(),SIGKILL);
        exit(1);
    }
    $waited=false;
    try {
        for ($i=0;$i<$polls;$i++) {
            $holder->statement('SELECT pg_stat_clear_snapshot()');
            $waited=$holder->table('pg_stat_activity')->where('application_name',$session)
                ->where('wait_event_type','Lock')->exists();
            if ($waited) break;
            usleep($delay);
        }
        $holder->commit();
    } catch (\Throwable $e) {
        $holder->rollBack();
        throw $e;
    } finally {
        do { $done=pcntl_waitpid($pid,$status); } while ($done<0 && pcntl_get_last_error()===PCNTL_EINTR);
        if ($done!==$pid || !pcntl_wifsignaled($status) || pcntl_wtermsig($status)!==SIGKILL)
            throw new \RuntimeException('Database rival did not complete');
    }
    return $waited;
}

final class FixtureStreams
{
    private static array $streams = [];

    private static array $protocols = [];

    public static function install(string $protocol,string $class): bool
    {
        if (in_array($protocol,stream_get_wrappers(),true) || !class_exists($class,false))
            throw new \Error('Expected an unused fixture protocol and local class');
        if (!stream_wrapper_register($protocol,$class)) return false;
        self::$protocols[$protocol]=true;
        return true;
    }

    public static function remove(string $protocol): bool
    {
        if (!isset(self::$protocols[$protocol])) throw new \Error('Not a fixture protocol');
        if (!stream_wrapper_unregister($protocol)) return false;
        unset(self::$protocols[$protocol]);
        return true;
    }

    public static function readFixture(string $path)
    {
        if (!isset(self::$protocols[explode('://',$path,2)[0]])) throw new \Error('Not a fixture protocol');
        return self::register(fopen($path,'rb'));
    }

    public static function child(string $code,bool $output): array
    {
        [$child,$pipes] = FixtureChild::start($code,$output);
        foreach ($pipes as $pipe) self::register($pipe);
        return [$child,$pipes];
    }

    public static function open(string $path, string $mode)
    {
        if (!in_array($path,['php://memory','php://temp'],true)) throw new \Error('Invalid fixture stream');
        return self::register(fopen($path,$mode));
    }

    public static function openFile(string $path, string $mode)
    {
        TemporaryFiles::check($path);
        return self::register(fopen($path,$mode));
    }

    public static function openCsv(string $path)
    {
        if (str_contains($path,'://') || !is_file($path) || !stream_is_local($path) ||
            !str_ends_with(strtolower($path),'.csv')) throw new \LogicException('Expected local CSV');
        return self::register(fopen($path,'r'));
    }

    public static function listener()
    {
        return self::register(stream_socket_server('tcp://127.0.0.1:0'));
    }

    private static function register($stream)
    {
        if ($stream !== false) self::$streams[get_resource_id($stream)] = $stream;
        return $stream;
    }

    public static function get(int $id)
    {
        return self::$streams[$id] ?? throw new \Error('Unknown fixture stream');
    }

    // A Laravel export may hand a read-only scratch file to a storage
    // mock. Its owner closes it. Expose it only while the callback runs.
    public static function borrow($stream): ?int
    {
        if (!is_resource($stream) || get_resource_type($stream)!=='stream') return null;
        $id=get_resource_id($stream);
        if (isset(self::$streams[$id])) return null;
        $storage=getenv('UNIT_STORAGE');
        $meta=stream_get_meta_data($stream);
        if (!$storage || realpath($storage)!==$storage || ($meta['wrapper_type'] ?? '')!=='plainfile' ||
            !in_array($meta['mode'],['r','rb'],true) || !isset($meta['uri'])) return null;
        $path=realpath($meta['uri']);
        if (!$path || !str_starts_with($path,$storage.'/app/') || !is_file($path)) return null;
        $stat=fstat($stream);
        if (!$stat || $stat['dev']!==stat($path)['dev'] || $stat['ino']!==fileinode($path)) return null;
        self::register($stream);
        return $id;
    }

    // A test callback may return a read-only stream for the application to consume.
    public static function adopt($stream)
    {
        return self::check($stream);
    }

    private static function readable($stream): bool
    {
        return !isset(self::$streams[get_resource_id($stream)]) && get_resource_type($stream)==='stream' &&
            in_array(stream_get_meta_data($stream)['mode'],['r','rb'],true);
    }

    public static function release(int $id): void
    {
        unset(self::$streams[$id]);
    }

    public static function check($stream)
    {
        if (is_resource($stream) && self::readable($stream)) self::register($stream);
        if (!is_resource($stream) || self::get(get_resource_id($stream)) !== $stream)
            throw new \Error('Expected an open fixture stream');
        return $stream;
    }

    public static function clear(): void
    {
        foreach (self::$streams as $stream) if (is_resource($stream)) fclose($stream);
        self::$streams = [];
        foreach (array_keys(self::$protocols) as $protocol) self::remove($protocol);
    }
}

function eachCollection(\Illuminate\Support\Enumerable $items, \Closure $callback): \Illuminate\Support\Enumerable
{
    return $items->each($callback);
}

function filesystemAdapter(\Illuminate\Filesystem\FilesystemAdapter $disk): \Illuminate\Filesystem\FilesystemAdapter
{
    return $disk;
}

// Accept only a renamed, scalar private timestamp in a job created here.
// The rest of the serialized bytes, including the class, must match exactly.
final class FixtureJobs
{
    public static array $originals=[];

    public static function remember(object $job): string
    {
        $wire=serialize($job);
        if ($job instanceof \Illuminate\Contracts\Queue\ShouldQueue) self::$originals[$wire]=$job::class;
        return $wire;
    }

    public static function restore(string $wire,string $class): object
    {
        if ((self::$originals[$wire] ?? null)!==$class) throw new \LogicException('Unrecorded queue payload');
        return unserialize($wire,['allowed_classes'=>[$class,\Carbon\Carbon::class,\Illuminate\Support\Carbon::class,
            \Carbon\CarbonImmutable::class,\DateTime::class,\DateTimeImmutable::class]]);
    }

    public static function revision(string $wire): object
    {
        foreach (self::$originals as $original=>$class) {
            $pattern='~s:(\d+):"\x00'.preg_quote($class,'~').'\x00([A-Za-z_]\w*At)";s:(\d+):"([0-9T: .+-]+)";~';
            if (preg_match_all($pattern,$original,$a)!==1 || preg_match_all($pattern,$wire,$b)!==1 ||
                $a[2][0]===$b[2][0] || (int)$b[1][0]!==strlen($class)+2+strlen($b[2][0]) ||
                (int)$b[3][0]!==strlen($b[4][0]) ||
                preg_replace($pattern,'#',$wire)!==preg_replace($pattern,'#',$original)) continue;
            $result=unserialize($wire,['allowed_classes'=>[$class]]);
            if ($result instanceof $class) return $result;
        }
        throw new \Error('Expected a local queued job with one revised timestamp');
    }
}

function queueJob(object $job): object
{
    if (!in_array(\Illuminate\Queue\InteractsWithQueue::class,class_uses_recursive($job),true))
        throw new \Error('Expected a Laravel queue job');
    return $job;
}

// The protocol writes directly to its stream. Never drain an application
// buffer or allow a GD encoder to write image bytes into the protocol.
final class FixtureBuffer
{
    private static array $levels = [];

    public static function start(): bool
    {
        if (!ob_start()) return false;
        self::$levels[] = ob_get_level();
        return true;
    }

    private static function check(): void
    {
        if (!self::$levels || end(self::$levels)!==ob_get_level()) throw new \Error('Expected a fixture buffer');
    }

    public static function output(\Closure $encoder, \GdImage $image, mixed ...$options): bool
    {
        self::check();
        return $encoder($image,...$options);
    }

    public static function take(): string|false
    {
        self::check();
        array_pop(self::$levels);
        return ob_get_clean();
    }

    public static function finish(): void
    {
        if (!self::$levels) return;
        try {
            // PHPUnit may already have unwound these at the end of the test.
            while (self::$levels && end(self::$levels)>ob_get_level()) array_pop(self::$levels);
            if (!self::$levels) return;
            while (self::$levels) self::take();
        } finally {
            self::$levels = [];
        }
        throw new \Error('Unclosed fixture buffer');
    }
}

function applicationSearch(string $pattern,bool $relative,bool $basic): ?string
{
    $root = realpath(\app_path());
    if (!$root || !is_dir($root) || $root!==realpath(\base_path('app')) ||
        str_contains($pattern,"\0") || strlen($pattern)>8192) throw new \LogicException('Expected application source scan');
    $command = ['/usr/bin/grep',$basic ? '-rln' : '-rlE','--include=*.php','-e',$pattern,'--',$relative?'app/':$root];
    $process = proc_open($command,[0=>['file','/dev/null','r'],1=>['pipe','w'],2=>['file','/dev/null','w']],
        $pipes,dirname($root));
    if (!is_resource($process)) throw new \RuntimeException('Cannot start source scan');
    try {
        $matches = stream_get_contents($pipes[1]);
    } finally {
        fclose($pipes[1]);
        $status = proc_close($process);
    }
    if ($matches===false || !in_array($status,[0,1],true)) throw new \RuntimeException('Source scan failed');
    return $matches==='' ? null : $matches;
}

function applicationUrl(string $class,string $name): string
{
    if (!str_starts_with($class,'App\\') || !str_ends_with($name,'_URL'))
        throw new \LogicException('Expected application URL constant');
    $constant = new \ReflectionClassConstant($class,$name);
    if (!$constant->isPublic() || !is_string($url=$constant->getValue()))
        throw new \LogicException('Expected public URL');
    return $url;
}

function invokeEnumMethod(string $class,string $name): mixed
{
    if (!str_starts_with($class,'App\\') || !enum_exists($class))
        throw new \LogicException('Expected an application enum');
    $method = new \ReflectionMethod($class,$name);
    if (!$method->isStatic() || !$method->isPublic() || $method->getNumberOfRequiredParameters() ||
        $method->getDeclaringClass()->getName()!==$class) throw new \LogicException('Expected a public static enum method');
    return $class::$name();
}

function enumCaseNamed(string $class,string $name): \UnitEnum
{
    foreach ($class::cases() as $case) if ($case->name===$name) return $case;
    throw new \Error('Unknown enum case '.$class.'::'.$name);
}

function requireMessage(string $message): string
{
    return $message;
}

function containsValue(mixed $subject, mixed $needle): bool
{
    if (is_string($subject)) return str_contains($subject,(string)$needle);
    if ($subject instanceof \SplObjectStorage) {
        return is_object($needle) && $subject->offsetExists($needle);
    }
    if (!is_iterable($subject)) invalidExpectation('iterable');
    foreach ($subject as $value) {
        if ($value === $needle) return true;
    }
    return false;
}

// Let PHPUnit traverse values once, including cycles. Its own closure
// comparator works for application files, but generated locations are shared.
function generatedClosure(\Closure $closure): bool
{
    $file=(new \ReflectionFunction($closure))->getFileName();
    return $file!==false && ($file===__FILE__ || str_starts_with($file,__FILE__.'(') ||
        str_starts_with($file,__DIR__.'/expressions/') ||
        in_array($file,[__DIR__.'/bindings.php',__DIR__.'/strict.php'],true));
}

function guardedComparison(\Closure $compare): mixed
{
    $factory=\SebastianBergmann\Comparator\Factory::getInstance();
    $guard=new class($factory->getComparatorFor($compare,$compare)) extends \SebastianBergmann\Comparator\Comparator {
        public function __construct(private \SebastianBergmann\Comparator\Comparator $original) {}

        public function accepts(mixed $expected,mixed $actual): bool
        {
            return $expected instanceof \Closure && $actual instanceof \Closure;
        }

        public function assertEquals(mixed $expected,mixed $actual,float $delta=0.0,bool $canonicalize=false,bool $ignoreCase=false,array &$processed=[]): void
        {
            if ($expected===$actual) return;
            if (generatedClosure($expected) || generatedClosure($actual))
                throw new Stopped('Closure equality needs the original declaration');
            try {
                $this->original->assertEquals($expected,$actual,$delta,$canonicalize,$ignoreCase,$processed);
            } finally {
                // PHPUnit 13 otherwise tries to emit a warning through a
                // PHPUnit test case stack that the Rust runner does not have.
                $factory=\SebastianBergmann\Comparator\Factory::getInstance();
                if (method_exists($factory,'resetClosureComparisonTracking')) $factory->resetClosureComparisonTracking();
            }
        }
    };
    $factory->register($guard);
    try { return $compare(); }
    finally { $factory->unregister($guard); }
}


function equality(mixed $actual, string $method, mixed $expected, mixed $delta=null): bool
{
    $constraint=match ($method) {
        'toEqual'=>new \PHPUnit\Framework\Constraint\IsEqual($expected),
        'toEqualCanonicalizing'=>new \PHPUnit\Framework\Constraint\IsEqualCanonicalizing($expected),
        'toEqualWithDelta'=>new \PHPUnit\Framework\Constraint\IsEqualWithDelta($expected,$delta),
    };
    if ((!is_array($actual) && !is_object($actual)) || (!is_array($expected) && !is_object($expected)))
        return $constraint->evaluate($actual,'',true);

    return guardedComparison(static fn()=>$constraint->evaluate($actual,'',true));
}

function keyEquals(mixed $subject, string|int $key, mixed $expected): bool
{
    $current = keySubject($subject);
    // A literal dotted key takes precedence over a nested path.
    $path = array_key_exists($key,$current) ? [$key] : explode('.',(string)$key);
    foreach ($path as $part) {
        if (!is_array($current) || !array_key_exists($part,$current)) return false;
        $current = $current[$part];
    }
    return equality($current,'toEqual',$expected);
}

function keySubject(mixed $value): array
{
    return is_object($value) && method_exists($value,'toArray') ? $value->toArray() : (array)$value;
}

// Register once per dispatcher, including in reusable workers. Keep active
// counters only until the current case finishes, even when it aborts.
function watchQueries(mixed $expected, ?string $connection): void
{
    if (!is_int($expected)) throw new \TypeError('Expected an integer query count');
    $db = \Illuminate\Container\Container::getInstance()->make('db')->connection($connection);
    $events = $db->getEventDispatcher() ?? throw new \LogicException('Database events unavailable');
    static $registered;
    $registered ??= new \WeakMap();
    if (!isset($registered[$events])) {
        $id = spl_object_id($events);
        $db->listen(static function (\Illuminate\Database\Events\QueryExecuted $event) use ($id): void {
            foreach (Registry::$queryCounts as $counter) {
                if ($counter->dispatcher === $id && (!$counter->filter || $counter->db === $event->connection)) {
                    $counter->actual++;
                    $counter->queries[] = $event->sql;
                }
            }
        });
        $registered[$events] = true;
    }
    Registry::$queryCounts[] = (object)[
        'expected'=>$expected, 'actual'=>0, 'queries'=>[], 'db'=>$db,
        'dispatcher'=>spl_object_id($events), 'filter'=>$connection!==null,
    ];
}

function databaseQuery(string|\Illuminate\Database\Eloquent\Model $table, ?string $connection): \Illuminate\Database\Query\Builder
{
    if (is_string($table) && is_subclass_of($table,\Illuminate\Database\Eloquent\Model::class)) $table = new $table();
    if (is_object($table)) {
        $connection = $connection ?: $table->getConnectionName();
        $table = $table->getTable();
    }
    $db = \Illuminate\Container\Container::getInstance()->make('db');
    return $db->connection($connection ?: $db->getDefaultConnection())->table($table);
}

function databaseHas($table, array $data, ?string $connection): bool
{
    // Laravel asserts on each row of a list of them. Any other list has numbers for columns.
    if ($data && array_is_list($data) && array_all($data,static fn($row)=>is_array($row))) throw new \RuntimeException('Expected one row of column values');
    if ($table instanceof \Illuminate\Database\Eloquent\Model) {
        $data = [$table->getKeyName()=>$table->getKey(),...$data];
    }
    return databaseQuery($table,$connection)->where($data)->exists();
}

// Both assertions require an existing row. A missing row is not a live row.
function databaseSoftState(string|\Illuminate\Database\Eloquent\Model|iterable $table, array $data,
    ?string $connection, string $column, bool $deleted): bool
{
    if (is_iterable($table)) {
        // Keep Laravel's version-specific iteration and model/connection handling.
        $method = $deleted ? 'assertSoftDeleted' : 'assertNotSoftDeleted';
        bindContext(function () use ($method,$table,$data,$connection,$column) {
            $this->$method($table,$data,$connection,$column);
        })();
        return true;
    }
    if ($data && array_is_list($data)) throw new \RuntimeException('Expected one row of column values');
    if ($table instanceof \Illuminate\Database\Eloquent\Model) {
        if (in_array(\Illuminate\Database\Eloquent\SoftDeletes::class,class_uses_recursive($table),true)) {
            $data[$table->getKeyName()] = $table->getKey();
            $connection = $table->getConnectionName();
            $column = $table->getDeletedAtColumn();
        }
    } elseif (is_subclass_of($table,\Illuminate\Database\Eloquent\Model::class)) {
        $table = new $table();
        $column = $table->getDeletedAtColumn() ?: $column;
    }
    $query = databaseQuery($table,$connection)->where($data);
    return ($deleted ? $query->whereNotNull($column) : $query->whereNull($column))->exists();
}

function queryParams(string $query): array
{
    parse_str($query,$params);
    return $params;
}

function offsetValue(\ArrayAccess|\SimpleXMLElement $object, mixed $key): mixed
{
    return $object[$key];
}

function browserModules(array $values): array
{
    if (!array_is_list($values)) throw new \InvalidArgumentException('Expected browser module list');
    return array_map(static function ($value): string {
        if ($value instanceof \BackedEnum) return (string)$value->value;
        if (is_string($value)) return $value;
        throw new \InvalidArgumentException('Expected browser module name or backed enum');
    },$values);
}

function context(): object
{
    if (!is_object(Registry::$context)) throw new \RuntimeException('Bootstrap must return a test context');
    return Registry::$context;
}

function contextAssertions(): int
{
    $context=context();
    return (class_exists(\PHPUnit\Framework\Assert::class) ? \PHPUnit\Framework\Assert::getCount() : 0)+
        ($context instanceof \PHPUnit\Framework\TestCase ? $context->numberOfAssertionsPerformed() : 0);
}

// Run test code that reads $this against the context. PHP refuses the scope of an
// internal class such as stdClass, whose properties are all public anyway.
function bindContext(\Closure $code): \Closure
{
    $context = context();
    return \Closure::bind($code,$context,(new \ReflectionObject($context))->isInternal() ? 'static' : $context::class);
}

// The body of a Pest test is code of its test case: it reaches the protected members of the case, and the private
// ones that its own class or the traits of `uses()` declare. The steps of a test that names $this run like that.
function inTest(\Closure $steps): \Closure
{
    $context = Registry::$context;
    return !is_object($context) || (new \ReflectionObject($context))->isInternal() ? $steps : \Closure::bind($steps,null,$context::class);
}

function requireTraitMethod(string $type, string $name, string $hash, int $line): void
{
    $method = new \ReflectionMethod(context(),$name);
    $source = new \ReflectionMethod($type,$name);
    $file = $source->getFileName();
    if (!$file || $file!==$method->getFileName() || $source->getStartLine()!==$method->getStartLine() ||
        $source->getStartLine()!==$line || hash_file('sha256',$file)!==$hash) {
        throw new \Error('Test trait method changed: '.$name);
    }
}

function requireContext(string $type): void
{
    $instance = context();
    if ($instance instanceof $type) return;
    if (function_exists('class_uses_recursive') && in_array($type, class_uses_recursive($instance),true)) return;
    throw new \RuntimeException("Missing test context requirement: $type");
}

// Pest binds its test body to the test case. Reproduce this scope only
// for a static, zero-argument fixture from an explicitly required trait.
function traitFixture(string $name, array $requirements): mixed
{
    $instance = context();
    if (!method_exists($instance,$name)) throw new \Error('Missing trait fixture');
    $method = new \ReflectionMethod($instance,$name);
    if (!$method->isStatic() || $method->isPrivate() || $method->getNumberOfRequiredParameters())
        throw new \Error('Unsupported trait fixture signature');
    foreach ($requirements as $type) {
        if (!trait_exists($type) || !method_exists($type,$name)) continue;
        $source = new \ReflectionMethod($type,$name);
        if (!$source->isStatic() || $source->isPrivate() || $source->isAbstract() ||
            !$source->getFileName() || $method->getFileName()!==$source->getFileName() ||
            $method->getStartLine()!==$source->getStartLine()) continue;
        return (function () use ($name) { return static::$name(); })->call($instance);
    }
    throw new \Error('Expected a method from a declared test trait');
}

function browserFooterAmount(mixed $raw, string $format): ?float
{
    if ($raw===null || $raw==='') return null;
    $value=preg_replace('/[^\d.,-]/','',(string)$raw) ?? '';
    if ($format==='spanish') return (float)str_replace(['.',','],['','.'],$value);
    if ($format!=='mixed') throw new \LogicException('Unknown footer format');
    $comma=strrpos($value,',');
    $point=strrpos($value,'.');
    if ($comma!==false && $point!==false) {
        $value=str_replace($comma>$point ? '.' : ',','',$value);
        return (float)str_replace(',','.',$value);
    }
    $position=$comma!==false ? $comma : $point;
    if ($position===false) return (float)$value;
    $replacement=strlen($value)-$position===3 ? '.' : '';
    return (float)str_replace($value[$position],$replacement,$value);
}

function browserCellCounts(array $cells, int $width, array $indices): array
{
    if (count($cells)<$width) throw new \RuntimeException("Expected at least $width table cells");
    return array_map(static fn(int $index): int => (int)$cells[$index],$indices);
}

function browserNumber(string $raw, string $mode): int|float
{
    if ($mode==='integer') return (int)$raw;
    if ($mode==='digits') {
        $digits=preg_replace('/[^\d-]/u','',$raw) ?? '';
        if ($digits==='') throw new \RuntimeException('Expected a signed integer in the displayed text');
        return (int)$digits;
    }
    if ($mode==='total') {
        if (preg_match('/de\s+([\d.]+)/u',$raw,$matches)!==1) throw new \RuntimeException('Missing pagination total');
        return (int)str_replace('.','',$matches[1]);
    }
    if ($mode!=='amount') throw new \LogicException('Unknown browser number format');
    $number=preg_replace('/[^\d,.-]/u','',$raw) ?? '';
    $number=str_replace(['.',','],['','.'],$number);
    if ($number==='' || !is_numeric($number)) throw new \RuntimeException('Invalid localized amount');
    return (float)$number;
}

function browserNotificationFile(): string
{
    $path=getenv('LARAVEL_TEST_EFFECTS');
    if (!$path || !app()->environment('testing')) throw new \Error('Expected isolated browser notifications');
    return dirname($path).'/notifications.jsonl';
}

function browserNotifications(): void
{
    \Illuminate\Support\Facades\Notification::fake();
    if (file_put_contents(browserNotificationFile(),'',LOCK_EX)===false) throw new \Error('Cannot prepare notifications');
}

function browserAssertSentTo(object $recipient, string $notification): void
{
    $fake=notificationFake(\Illuminate\Support\Facades\Notification::getFacadeRoot());
    if ($fake->sent($recipient,$notification)->isNotEmpty()) return;
    $expected=[$recipient::class,(string)$recipient->getKey(),$notification];
    $file=fopen(browserNotificationFile(),'rb');
    if (!$file) throw new \Error('Cannot read notifications');
    try {
        if (!flock($file,LOCK_SH)) throw new \Error('Cannot lock notifications');
        while (($line=fgets($file))!==false) {
            if (json_decode($line,true,flags:JSON_THROW_ON_ERROR)===$expected) return;
        }
    } finally {
        fclose($file);
    }
    throw new \AssertionError("Expected $notification for ".$recipient::class);
}

function browserHttpResponses(array $responses): void
{
    $path=getenv('LARAVEL_TEST_EFFECTS');
    if (!$path || !app()->environment('testing')) throw new \Error('Expected isolated browser HTTP fixtures');
    $plan=json_encode($responses,JSON_THROW_ON_ERROR | JSON_PRESERVE_ZERO_FRACTION);
    if (file_put_contents(dirname($path).'/http-responses.json',$plan,LOCK_EX)!==strlen($plan)) {
        throw new \Error('Cannot write browser HTTP responses');
    }
    \Illuminate\Support\Facades\Http::preventStrayRequests();
    \Illuminate\Support\Facades\Http::fake(array_map(
        static fn (array $reply)=>\Illuminate\Support\Facades\Http::response(...$reply),$responses));
}

// Define the same constant Pennant resolver in both Laravel applications.
// Never transfer closures or executable PHP between processes.
function browserFeature(string $feature, bool $enabled): void
{
    $path=getenv('LARAVEL_TEST_EFFECTS');
    if (!$path || !app()->environment('testing')) throw new \Error('Expected an isolated browser feature');
    \Laravel\Pennant\Feature::define($feature,static fn (): bool => $enabled);
    $line=json_encode([$feature,$enabled],JSON_THROW_ON_ERROR)."\n";
    if (file_put_contents(dirname($path).'/features.jsonl',$line,FILE_APPEND|LOCK_EX)!==strlen($line)) {
        throw new \Error('Cannot write browser feature');
    }
}

// Use the same isolated root as TestingBridge across requests and the CLI.
function browserDisk(string $disk): void
{
    $path = getenv('LARAVEL_TEST_EFFECTS');
    if (!$path || !preg_match('/^[A-Za-z0-9_-]+$/D',$disk)) throw new \Error('Invalid browser disk');
    \Illuminate\Support\Facades\Storage::set($disk, \Illuminate\Support\Facades\Storage::build([
        'driver'=>'local','root'=>dirname($path).'/disks/'.$disk,
    ]));
}

function notificationFake(\Illuminate\Support\Testing\Fakes\NotificationFake $fake): \Illuminate\Support\Testing\Fakes\NotificationFake
{
    return $fake;
}

function mockTarget(\Mockery\LegacyMockInterface|\Mockery\ExpectationInterface|\Mockery\HigherOrderMessage $mock): object
{
    // An expectation continues the chain on its mock: ->andReturn($a)->shouldReceive('b').
    return $mock instanceof \Mockery\ExpectationInterface ? $mock->getMock() : $mock;
}

// The objects of createMock() too: the runner checks what they expect when the body ends.
function expectsTarget(\Mockery\MockInterface|\LaravelJsonApi\Testing\TestBuilder|\PHPUnit\Framework\MockObject\Stub|\PHPUnit\Framework\MockObject\MockObject $target): object
{
    return $target;
}

// Datasets may name the class under test, such as a seeder.
function applicationClass(mixed $class): string
{
    // PHP accepts an object as the operand of new, including an anonymous model.
    if (is_object($class)) $class = $class::class;
    // A JSON:API schema may name a package model, such as a permission role.
    if (is_string($class) && is_subclass_of($class,\Illuminate\Database\Eloquent\Model::class)) return $class;
    if (!is_string($class) || !class_exists($class) ||
        !preg_match('/^\\\\?(?:App|Database|Tests\\\\Support)\\\\/',$class)) throw new \Error('Unlisted constructor');
    return $class;
}

// A loop that runs whole in PHP checks its expectations here, with the rules of
// Value::check in runtime.rs. The count goes back to Rust, and a failure stops the test.
final class NativeCheckFailed extends \Error {}

function native_check(int &$checks, string $matcher, bool $negated, int $line, mixed $actual, mixed ...$args): void
{
    $want = $args[0] ?? null;
    $unary = in_array($matcher, ['toBeTrue','toBeFalse','toBeNull','toBeEmpty','toBeString','toBeInt','toBeArray','toBeBool','toBeFloat'], true);
    $hasKey = static function (mixed $array, int|string $key): bool {
        $lookup = static fn(mixed $value, string $segment): array => is_array($value) && array_key_exists($segment, $value) ? [true, $value[$segment]] : [false, null];
        if (is_array($actual = $array) && array_key_exists($key, $actual)) return true;
        if (is_int($key)) return false;
        foreach (explode('.', $key) as $segment) {
            [$found, $actual] = $lookup($actual, $segment);
            if (!$found) return false;
        }
        return true;
    };
    $number = static fn(mixed $value): float|int => is_int($value) || is_float($value) ? $value :
        (is_string($value) && is_numeric($value) ? +$value : throw new \Error("unsupported operands for $matcher"));
    $passed = match ($matcher) {
        'toBe' => $actual === $want,
        'toBeTrue' => $actual === true,
        'toBeFalse' => $actual === false,
        'toBeNull' => $actual === null,
        'toHaveCount' => is_countable($actual) && is_int($want) ? count($actual) === $want :
            throw new \Error("unsupported operands for $matcher"),
        // Objects and mixed operands take the path of the regular translation.
        'toContain' => match (true) {
            is_object($actual) || (is_string($actual) && !is_string($want)) => containsValue($actual, $want),
            is_array($actual) => in_array($want, $actual, true),
            is_string($actual) => str_contains($actual, $want),
            default => throw new \Error("unsupported operands for $matcher"),
        },
        'toEqual','toEqualCanonicalizing','toEqualWithDelta' => equality($actual,$matcher,$want,$args[1] ?? null),
        'toBeEmpty' => $actual instanceof \Countable ? count($actual) === 0 :
            (is_object($actual) ? throw new \Error("unsupported operands for $matcher") : empty($actual)),
        'toHaveKey' => is_int($want) || is_string($want) ? $hasKey(is_array($actual) ? $actual : keySubject($actual), $want) :
            throw new \Error("unsupported operands for $matcher"),
        'toBeInstanceOf' => is_string($want) ? $actual instanceof $want : throw new \Error("unsupported operands for $matcher"),
        'toStartWith' => is_string($actual) && is_string($want) && $want!=='' ? str_starts_with($actual, $want) : throw new \Error("unsupported operands for $matcher"),
        'toEndWith' => is_string($actual) && is_string($want) && $want!=='' ? str_ends_with($actual, $want) : throw new \Error("unsupported operands for $matcher"),
        'toBeString' => is_string($actual),
        'toBeInt' => is_int($actual),
        'toBeArray' => is_array($actual),
        'toBeBool' => is_bool($actual),
        'toBeFloat' => is_float($actual),
        'toBeGreaterThan' => $number($actual) > $number($want),
        'toBeLessThan' => $number($actual) < $number($want),
        'toBeGreaterThanOrEqual' => $number($actual) >= $number($want) && atLeast($actual,$want),
        'toBeLessThanOrEqual' => $number($actual) <= $number($want) && atLeast($want,$actual),
    };
    ++$checks;
    if ($passed === $negated) {
        $message = $args[$unary ? 0 : ($matcher === 'toEqualWithDelta' ? 2 : 1)] ?? '';
        $detail=($negated ? 'not ' : '')."$matcher at PHP line $line".($message === '' ? '' : " - $message");
        // The standalone runner has no PHPUnit dependency.
        if (!class_exists(\PHPUnit\Framework\ExpectationFailedException::class)) throw new NativeCheckFailed($detail);
        throw Registry::$failure = new \PHPUnit\Framework\ExpectationFailedException($detail);
    }
}

function asClosure(array|object $value): \Closure
{
    if ($value instanceof \Closure) return $value;
    // PHP invokes any object with __invoke, such as Laravel's SerializableClosure
    // in batch callbacks or a Seeder.
    if (is_object($value)) {
        if (!is_callable($value)) throw new \Error('Expected an invokable object');
        return \Closure::fromCallable($value);
    }
    // Laravel config files commonly use [ApplicationClass::class, 'method'].
    if (!array_is_list($value) || count($value)!==2 || !(is_string($value[0]) || is_object($value[0])) ||
        !str_starts_with(is_object($value[0]) ? $value[0]::class : $value[0],'App\\') || !is_string($value[1]) || !is_callable($value)) {
        throw new \Error('Expected an application callable');
    }
    return \Closure::fromCallable($value);
}

function jsonApiType(\LaravelJsonApi\Testing\TestBuilder $builder, string $resource): object
{
    return $builder->expects($resource);
}

function pendingCommand(\Illuminate\Testing\PendingCommand $command): \Illuminate\Testing\PendingCommand
{
    return $command;
}

function apiResponse(\LaravelJsonApi\Testing\TestResponse $response): \LaravelJsonApi\Testing\TestResponse
{
    return $response;
}

function scopeClass(mixed $class): string
{
    if (!is_string($class) || !str_starts_with($class,'App\\') ||
        !is_subclass_of($class,\Illuminate\Database\Eloquent\Scope::class))
        throw new \Error('Expected an application model scope');
    return $class;
}

function payloadOption(object $payload, string $method, mixed $value): mixed
{
    // A page answers a method by its name, whether the test writes the name or computes it.
    if (class_exists(BrowserPage::class,false) && $payload instanceof BrowserPage && preg_match('/^[a-z][a-zA-Z]*$/D',$method))
        return $payload->$method($value);
    if ($payload instanceof \Spatie\LaravelData\Contracts\IncludeableData && is_string($value)) {
        if ($method==='include') return $payload->include($value);
        if ($method==='exclude') return $payload->exclude($value);
    }
    if (!str_starts_with($payload::class,'Tests\\Support\\Payloads\\') ||
        !preg_match('/^with[A-Z][a-zA-Z0-9_]*$/D',$method) || !method_exists($payload,$method))
        throw new \Error('Unknown test payload option');
    $option = new \ReflectionMethod($payload,$method);
    if (!$option->isPublic() || $option->isStatic() || $option->getNumberOfParameters()!==1 ||
        $option->getParameters()[0]->isPassedByReference()) throw new \Error('Invalid test payload option');
    $result = $payload->$method($value);
    if (!$result instanceof $payload) throw new \Error('Expected a payload builder');
    return $result;
}

// Catalogue contracts call label(), code() and other non-boolean enum methods.
function enumCaseMethod(object $case, string $name): mixed
{
    if ($case instanceof \PHPUnit\Framework\TestCase || $case instanceof \Mockery\LegacyMockInterface) throw new \Error('Expected an application object');
    if (!method_exists($case,$name) || str_starts_with($name,'__')) throw new \Error('Unknown enum method');
    $method = new \ReflectionMethod($case,$name);
    if (!$method->isPublic() || $method->isStatic() || $method->getNumberOfRequiredParameters())
        throw new \Error('Expected a public enum instance method without required arguments');
    return $case->$name();
}

function enumPredicate(\UnitEnum $case, string $name): bool
{
    if (!method_exists($case,$name) || str_starts_with($name,'__')) throw new \Error('Unknown enum predicate');
    $method = new \ReflectionMethod($case,$name);
    if (!$method->isPublic() || $method->isStatic() || $method->getNumberOfRequiredParameters() ||
        (string)$method->getReturnType()!=='bool') throw new \Error('Expected an enum predicate');
    return $case->$name();
}

function modelClass(mixed $class): string
{
    if (!is_string($class) || !is_subclass_of($class,\Illuminate\Database\Eloquent\Model::class))
        throw new \Error('Expected an Eloquent model class');
    return $class;
}

function factoryState(\Illuminate\Database\Eloquent\Factories\Factory $factory, string $state): object
{
    $base = \Illuminate\Database\Eloquent\Factories\Factory::class;
    if (!method_exists($factory,$state) || method_exists($base,$state) ||
        preg_match('/^(?:__|assert|expect|should|mock)/i',$state)) {
        throw new \Error('Unknown factory state');
    }
    $method = new \ReflectionMethod($factory,$state);
    if (!$method->isPublic() || $method->isStatic() || $method->getNumberOfRequiredParameters()) {
        throw new \Error('Invalid factory state');
    }
    $result = $factory->$state();
    if (!$result instanceof $base) throw new \Error('Expected a factory state');
    return $result;
}

function phpSourcePaths(\RecursiveIteratorIterator $files,array $excluded): array
{
    $paths=[];
    foreach ($files as $file) {
        if (!$file->isFile() || $file->getExtension()!=='php') continue;
        $path=$file->getPathname();
        foreach ($excluded as $part) if (str_contains($path,$part)) continue 2;
        $paths[]=$path;
    }
    return $paths;
}

function matchingPhpPaths(array $roots,array $matches,string $pattern,?string $underPrefix): array
{
    // Keep PHP array overwrite and iteration order even for overlapping roots.
    $sources=[];
    foreach ($roots as $root) {
        $files=new \RecursiveIteratorIterator(new \RecursiveDirectoryIterator(\base_path($root),\FilesystemIterator::SKIP_DOTS));
        foreach ($files as $file) {
            if ($file->getExtension()==='php') {
                $sources[str_replace(\base_path().'/', '', $file->getPathname())]=(string)file_get_contents($file->getPathname());
            }
        }
    }
    foreach ($sources as $path=>$contents) {
        if (($underPrefix===null || str_starts_with($path,$underPrefix)) && preg_match($pattern,$contents)===1) {
            $matches[]=$path;
        }
    }
    return $matches;
}

function filesWithExtension(iterable $files, string $extension): \Generator
{
    foreach ($files as $file) {
        if ($file->isDir() || $file->getExtension() !== $extension) continue;
        yield $file;
    }
}

function matchingSources(array $paths, array $literals): \Generator
{
    foreach ($paths as $path) {
        $source=readLocalFile($path);
        if ($source===false) throw new \RuntimeException('Cannot read source');
        foreach ($literals as $literal) {
            if (str_contains($source,$literal)) {
                yield $path=>$source;
                break;
            }
        }
    }
}

function tokenCandidates(iterable $files, string $literal): \Generator
{
    foreach ($files as $path=>$source) {
        if (!is_string($source) || str_contains($source,$literal)) yield $path=>$source;
    }
}

// Project the token text in the process that owns the PHP tokenizer.
function uncommentedTokens(string $source): string
{
    $result='';
    foreach (token_get_all($source) as $token) {
        if (is_array($token) && in_array($token[0],[T_COMMENT,T_DOC_COMMENT],true)) continue;
        $result.=is_array($token) ? $token[1] : $token;
    }
    return $result;
}

function pixelCoordinates(\GdImage $image, int $size, int $threshold): array
{
    $xs = $ys = [];
    $x = null;
    for ($y=0; $y<$size; ++$y) {
        for ($x=0; $x<$size; ++$x) {
            if ((imagecolorsforindex($image,imagecolorat($image,$x,$y))['red'] ?? 255)<$threshold) {
                $xs[]=$x;
                $ys[]=$y;
            }
        }
    }
    return [$xs,$ys,$x,$y];
}

function nextMatchingPixel(\GdImage $image, int $column, int $y, int $limit, int $mask, int $threshold): int
{
    while ($y < $limit && (imagecolorat($image,$column,$y) & $mask) > $threshold) ++$y;
    return $y;
}

// Give each task a fresh temporary directory even
// when several binaries use the same prefix at the same time.
final class TemporaryFiles
{
    private static ?string $directory = null;

    // Some exporters use a fixed /tmp root even when sys_temp_dir is
    // private. Only allow an empty directory at a name minted in this case.
    private static array $issued = [];
    private static array $owned = [];

    public static function freshUuid(): \Ramsey\Uuid\UuidInterface
    {
        $uuid = \Ramsey\Uuid\Uuid::uuid7();
        self::$issued['/tmp/'.$uuid.'.csv'] = true;
        return $uuid;
    }

    private static function releaseDirectory(string $path): bool
    {
        clearstatcache(true,$path);
        $stat = @lstat($path);
        if (!$stat || ($stat['mode'] & 0170000)!==0040000 ||
            [$stat['dev'],$stat['ino']]!==self::$owned[$path]) {
            throw new \Error('Temporary directory changed');
        }
        if (!rmdir($path)) throw new \Error('Expected an empty temporary directory');
        unset(self::$owned[$path]);
        return true;
    }

    // The pool runner gives each worker its own empty temporary directory.
    private static function disposable(): bool
    {
        $storage = getenv('UNIT_STORAGE');
        return $storage && getenv('UNIT_POOL')==='1' && sys_get_temp_dir()===realpath($storage).'/case';
    }

    // The suite runner deletes its temporary directory when it ends.
    private static function suite(): bool
    {
        $temporary = getenv('UNIT_SUITE_TEMP');
        return $temporary && sys_get_temp_dir()===$temporary;
    }

    public static function owns(string $path): bool
    {
        return (self::disposable() || self::suite()) && str_starts_with($path,sys_get_temp_dir().'/') &&
            realpath(dirname($path))===dirname($path) && !in_array(basename($path),['.','..'],true) &&
            (!is_link($path) || str_starts_with((string)realpath($path),sys_get_temp_dir().'/'));
    }

    public static function directory(): string
    {
        if (defined('UNIT_PRIVATE_TEMP')) return self::$directory = UNIT_PRIVATE_TEMP;
        // The application and the test must see the same directory. The suite's cases share it.
        if (self::suite()) return self::$directory = sys_get_temp_dir();
        if (self::$directory === null) {
            // The application and the test must see the same sys_get_temp_dir().
            if (self::disposable()) {
                self::$directory = sys_get_temp_dir();
                return self::$directory;
            }
            $root = realpath(sys_get_temp_dir());
            if ($root === false) throw new \Error('Missing temporary directory');
            $dir = $root.'/unit-'.bin2hex(random_bytes(16));
            if (!mkdir($dir,0700)) throw new \Error('Cannot create temporary directory');
            self::$directory = $dir;
            static $registered = false;
            if (!$registered) {
                register_shutdown_function(self::clear(...));
                $registered = true;
            }
        }
        return self::$directory;
    }

    private static ?string $cwd = null;

    public static function changeDirectory(string $path): bool
    {
        if (self::$cwd!==null && $path===self::$cwd) {
            $ok=chdir($path);
            if ($ok) self::$cwd=null;
            return $ok;
        }
        if (self::$cwd!==null || !str_starts_with($path,self::directory().'/') ||
            realpath($path)!==$path || !is_dir($path)) throw new \LogicException('Expected private working directory');
        $previous=getcwd();
        if ($previous===false || !chdir($path)) return false;
        self::$cwd=$previous;
        return true;
    }

    private static ?string $originalBase = null;

    public static function resourceRoot(array $inputs): void
    {
        if (!defined('UNIT_PRIVATE_TEMP') || self::$originalBase!==null || !\app()->environment('testing'))
            throw new \Error('Expected an isolated resource fixture');
        $base=self::directory().'/application';
        if (file_exists($base) || is_link($base) || !mkdir($base,0700))
            throw new \Error('Cannot prepare private resources');
        foreach ($inputs as $relative) {
            if (!preg_match('~^(?:[a-zA-Z0-9_-]+/)*[a-zA-Z0-9_-]+(?:[.][a-zA-Z0-9_-]+)+$~D',$relative))
                throw new \Error('Expected a relative resource file');
            $source=\resource_path($relative);
            $dest=$base.'/resources/'.$relative;
            if (!is_file($source) || realpath($source)!==$source ||
                (!is_dir(dirname($dest)) && !mkdir(dirname($dest),0700,true)) || !copy($source,$dest))
                throw new \Error('Cannot stage fixture resource');
        }
        self::$originalBase=\app()->basePath();
        \app()->setBasePath($base);
    }

    public static function fixtureRoot(string $dir): void
    {
        if (!defined('UNIT_PRIVATE_TEMP') || self::$originalBase!==null ||
            !preg_match('~^tests/Support/Fixtures/[a-zA-Z0-9_-]+/$~D',$dir))
            throw new \Error('Expected an isolated fixture directory');
        $base = self::directory().'/application';
        if (file_exists($base) || is_link($base) || !mkdir($base.'/'.$dir,0700,true))
            throw new \Error('Cannot prepare temporary application root');
        self::$originalBase = \app()->basePath();
        \app()->setBasePath($base);
        if (\base_path()!==$base) throw new \Error('Cannot redirect fixture output');
    }

    public static function create(string $prefix): string
    {
        $path = tempnam(self::directory(),$prefix);
        if ($path === false || dirname($path) !== self::$directory) throw new \Error('Cannot create temporary file');
        return $path;
    }

    public static function clear(): void
    {
        self::$created = [];
        self::$issued = [];
        foreach (array_keys(self::$owned) as $path) self::releaseDirectory($path);
        if (self::$cwd!==null) self::changeDirectory(self::$cwd);
        if (self::$originalBase!==null) {
            \app()->setBasePath(self::$originalBase);
            self::$originalBase = null;
        }
        self::$links = [];
        $dir = self::$directory;
        self::$directory = null;
        if (self::suite() || (defined('UNIT_PRIVATE_TEMP') && $dir===UNIT_PRIVATE_TEMP)) return; // Rust owns this root.
        if ($dir === null || is_link($dir) || !is_dir($dir)) return;
        $entries = new \RecursiveDirectoryIterator($dir, \FilesystemIterator::SKIP_DOTS);
        foreach (new \RecursiveIteratorIterator($entries, \RecursiveIteratorIterator::CHILD_FIRST) as $entry) {
            if ($entry->isLink() || !$entry->isDir()) unlink($entry->getPathname());
            else rmdir($entry->getPathname());
        }
        if ($dir!==sys_get_temp_dir()) rmdir($dir);
    }

    private static ?array $present = null;

    // Remember what /tmp held before any test code ran. Listing a crowded /tmp takes
    // a tenth of a second per process, so skip it when no test code of the batch can
    // reach check(). Without a list, recent() refuses every /tmp path.
    public static function observe(string $batch): void
    {
        $code = '';
        foreach (['bindings.php','strict.php'] as $file) {
            $text = @file_get_contents($batch.'/'.$file);
            // A batch without strict test code has no strict.php.
            if ($text===false && $file==='strict.php' && is_file($batch.'/bindings.php')) continue;
            if ($text===false) { $code = null; break; }
            $code .= $text;
        }
        // The Rust of the batch writes the same calls, as `TemporaryFiles::remove(…)`.
        if ($code!==null) $code .= (string)@file_get_contents($batch.'/tests.rs');
        if ($code!==null && !preg_match('/\b(?:TemporaryFiles|FixtureStreams|FixtureEnvironment|FixtureChild)::/',$code)) return;
        // Names only: a stat per entry costs ten times more. A name that existed before
        // stays refused, even if the application replaces it.
        self::$present = array_flip(@scandir('/tmp',SCANDIR_SORT_NONE) ?: []);
    }

    // Application code may hardcode /tmp. Accept what this process has just made there.
    // The ctime alone does not tell: adding a file to an older directory renews it.
    private static function recent(string $path): bool
    {
        $name = explode('/',substr($path,5))[0];
        $top = '/tmp/'.$name;
        if (self::$present===null) return false;
        $parent = dirname($path);
        // An application may keep its /tmp directory between runs, and make a new one inside for each job.
        if (isset(self::$present[$name])) return str_starts_with($path,'/tmp/') && !str_contains($path,"\0") && $path===$parent.'/'.basename($path) &&
            !in_array(basename($path),['.','..'],true) && $parent!=='/tmp' && $parent!==$top &&
            !is_link($top) && realpath($parent)===realpath('/tmp').substr($parent,4) &&
            is_dir($parent) && fileowner($parent)===posix_geteuid() && self::born($parent) && !is_link($path) &&
            (!file_exists($path) || (is_file($path) && stat($path)['nlink']===1));
        // An unused UUID is a new output file that the application is about to fill.
        if ($parent==='/tmp' && preg_match('/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/D',basename($path)) &&
            @lstat($path)===false) return true;
        return str_starts_with($path,'/tmp/') && !str_contains($path,"\0") && !is_link($top) && file_exists($top) &&
            fileowner($top)===posix_geteuid() && filectime($top)>=($_SERVER['REQUEST_TIME'] ?? PHP_INT_MAX) &&
            ($parent==='/tmp' || realpath($parent)===realpath('/tmp').substr($parent,4)) && !is_link($path) &&
            (!file_exists($path) || (is_file($path) && stat($path)['nlink']===1));
    }

    // A file that the application has made in its own storage/app since this process started.
    // It asks for the birth time, which PHP does not know: the ctime of an older file renews.
    private static function stored(string $path): bool
    {
        $root = self::storage() ? realpath(self::storage().'/app') : false;
        if (!$root || str_contains($path,"\0") || is_link($path) || !is_file($path)) return false;
        $path = realpath(dirname($path)).'/'.basename($path);
        if (!str_starts_with($path,$root.'/') || stat($path)['nlink']!==1 || fileowner($path)!==posix_geteuid()) return false;
        return self::born($path);
    }

    private static function born(string $path): bool
    {
        $birth = (int)shell_exec((PHP_OS_FAMILY==='Darwin' ? '/usr/bin/stat -f %B ' : 'stat -c %W ').escapeshellarg($path));
        return $birth>=($_SERVER['REQUEST_TIME'] ?? PHP_INT_MAX);
    }

    public static function check(string $path): void
    {
        $dir = self::$directory;
        $parent = dirname($path);
        // The canonical parent check below rejects links and path traversal.
        if (defined('UNIT_PRIVATE_TEMP')) $dir = UNIT_PRIVATE_TEMP;
        // The application can create its own workspace. Allow it when the
        // runner gave this worker a disposable temporary directory.
        elseif (self::disposable() && str_starts_with($path,sys_get_temp_dir().'/')) $dir = sys_get_temp_dir();
        if (self::suite() && str_starts_with($path,sys_get_temp_dir().'/')) $dir = sys_get_temp_dir();
        // The suite's own storage directory, outside the application.
        $storage = realpath((string)getenv('LARAVEL_STORAGE_PATH'));
        if ($storage && str_starts_with($path,$storage.'/') && !str_starts_with($storage.'/',realpath((string)getenv('UNIT_LARAVEL_ROOT')).'/')) $dir = $storage;
        if (self::inApplication($path)) {
            if (self::ofApplication($path) || (realpath(dirname($path))===dirname($path) && self::stored($path))) return;
            throw new \Error("Not a case-owned file: $path");
        }
        if (self::recent($path)) return;
        if ($dir === null || str_contains($path,"\0") || !str_starts_with($path,$dir.'/') ||
            $path !== $parent.'/'.basename($path) || realpath($parent) !== $parent ||
            is_link($dir) || is_link($path) || in_array(basename($path),['.','..'],true) ||
            (file_exists($path) && (!is_file($path) || stat($path)['nlink'] !== 1))) {
            if (self::stored($path)) return;
            throw new \Error("Expected a case-local temporary file, not $path");
        }
    }

    // Only the case that created a regular file can change or remove it.
    private static array $created = [];

    private static function inApplication(string $path): bool
    {
        return class_exists(Suite::class,false) && str_starts_with($path,Suite::root().'/');
    }

    private static function ofApplication(string $path): bool
    {
        if (!self::inApplication($path) || !Suite::$writes) return false;
        Suite::writing();
        $relative = substr($path,strlen(Suite::root())+1);
        if (preg_match('~(?:^|/)(?:\.|vendor(?:/|$)|node_modules(?:/|$))|//|[\x00-\x1f]~',$relative) ||
            realpath(dirname($path))!==dirname($path) || !isset(self::$created[$path])) return false;
        clearstatcache(true,$path);
        $stat = @lstat($path);
        return $stat && is_file($path) && !is_link($path) && $stat['nlink']===1 &&
            self::$created[$path]===[$stat['dev'],$stat['ino']];
    }

    private static function createFile(string $path, string $data): int|false
    {
        Suite::writing();
        $relative = substr($path,strlen(Suite::root())+1);
        if (!Suite::$writes || preg_match('~(?:^|/)(?:\.|vendor(?:/|$)|node_modules(?:/|$))|//|[\x00-\x1f]~',$relative) ||
            realpath(dirname($path))!==dirname($path) || !($file=@fopen($path,'xb')))
            throw new \Error("Refusing to replace an application file: $path");
        try {
            $stat = fstat($file);
            self::$created[$path] = [$stat['dev'],$stat['ino']];
            return fwrite($file,$data);
        } finally {
            fclose($file);
        }
    }

    // File writes of a helper that stays in PHP. Same roots as the application.
    // Laravel's helpers are there with its package; the folder, only with an application that a test boots.
    private static function storage(): ?string
    {
        if (!function_exists('storage_path')) return null;
        $container = \Illuminate\Container\Container::class;
        return !class_exists($container) || method_exists($container::getInstance(),'storagePath') ? \storage_path() : null;
    }

    public static function nativeWrite(string $function, mixed ...$args): mixed
    {
        $reads = $function==='fopen' && (in_array($args[1] ?? '',['r','rb'],true) || str_starts_with((string)$args[0],'php://'));
        $paths = $reads ? [] : ($function==='copy' ? [$args[1]] : ($function==='rename' ? [$args[0],$args[1]] : [$args[0]]));
        $roots = array_filter(array_unique([self::directory(),sys_get_temp_dir(),realpath(sys_get_temp_dir()),'/tmp',
            self::storage()]));
        foreach ($paths as $path) {
            $inside = array_filter($roots,static fn($root)=>str_starts_with((string)$path,$root.'/'));
            if (self::inApplication((string)$path)) {
                if ($function==='file_put_contents' && count($args)===2) return self::write($path,$args[1]);
                if ($function==='unlink') {
                    self::check($path);
                    continue;
                }
                if (!self::ofApplication($path)) throw new \Error("Not a case-owned file: $path");
                continue;
            }
            if (!$inside || preg_match('~(^|/)\.\.(/|$)|\x00~',(string)$path)) throw new \Error('Expected a temporary or storage path');
        }
        return $function(...$args);
    }

    public static function makeDirectory(string $path, int $mode = 0777, bool $recursive = false): bool
    {
        if (isset(self::$issued[$path]) && !$recursive && $mode===0777) {
            unset(self::$issued[$path]);
            if (!@mkdir($path,0700)) throw new \Error('Expected a fresh directory name');
            $stat = lstat($path);
            if (!$stat || is_link($path)) throw new \Error('Invalid temporary directory');
            self::$owned[$path] = [$stat['dev'],$stat['ino']];
            return true;
        }
        $dir = defined('UNIT_PRIVATE_TEMP') ? UNIT_PRIVATE_TEMP : self::$directory;
        if ($dir === null || !str_starts_with($path,$dir.'/') || str_contains($path,"\0") ||
            is_link($dir)) throw new \Error('Expected a case-local directory');
        $parent = $dir;
        foreach (explode('/',substr($path,strlen($dir)+1)) as $part) {
            $parent .= '/'.$part;
            if ($part==='' || $part==='.' || $part==='..' || is_link($parent))
                throw new \Error('Expected a case-local directory');
        }
        return mkdir($path,$mode,$recursive);
    }

    public static function removeDirectory(string $path, bool $quiet): bool
    {
        if (isset(self::$owned[$path])) return self::releaseDirectory($path);
        $dir = defined('UNIT_PRIVATE_TEMP') ? UNIT_PRIVATE_TEMP : self::$directory;
        if ($dir === null || !str_starts_with($path,$dir.'/') || str_contains($path,"\0") ||
            realpath($path) !== $path || !is_dir($path)) throw new \Error('Expected a case-local directory');
        return $quiet ? @rmdir($path) : rmdir($path);
    }

    public static function image(\Closure $encoder, \GdImage $image, string $path, ...$options): bool
    {
        self::check($path);
        return $encoder($image,$path,...$options);
    }

    public static function pdf(string $operation,string $source,?string $output=null): mixed
    {
        self::check($source);
        if (!is_file($source)) throw new \Error('Missing PDF fixture');
        if ($output!==null) self::check($output);
        $pdf = new \mikehaertl\pdftk\Pdf($source);
        return match ($operation) {
            'getData'=>$pdf->getData(),
            'getDataFields'=>$pdf->getDataFields(),
            'saveAs'=>$pdf->compress(false)->saveAs($output),
        };
    }

    public static function write(string $path, string $data): int|false
    {
        if (self::inApplication($path) && !self::ofApplication($path)) return self::createFile($path,$data);
        self::check($path);
        return file_put_contents($path,$data);
    }

    public static function permissions(string $path,int $mode): bool
    {
        self::check($path);
        if (!defined('UNIT_PRIVATE_TEMP') || !is_file($path) || !in_array($mode,[0600,0700],true))
            throw new \Error('Expected an isolated fixture');
        return chmod($path,$mode);
    }

    public static function copyLocal(string $from, string $to): bool
    {
        self::check($to);
        if (!stream_is_local($from) || str_contains($from,'://') || !is_file($from)) throw new \Error('Expected a local source');
        return copy($from,$to);
    }

    public static function touch(string $path): bool
    {
        self::check($path);
        return touch($path);
    }

    private static array $links = [];

    public static function readPng(string $path): \GdImage|false
    {
        self::check($path);
        return imagecreatefrompng($path);
    }

    public static function renderPage(int $page,string $output,string $input): void
    {
        self::check($input);
        self::check($output);
        if ($page<1 || $input===$output || str_contains($output,'%') ||
            file_get_contents($input,false,null,0,5)!=='%PDF-') throw new \LogicException('Expected local PDF');
        $process = new \Symfony\Component\Process\Process(['gs','-q','-dNOPAUSE','-dBATCH','-dSAFER',
            '-sDEVICE=pnggray','-r72','-dFirstPage='.$page,'-dLastPage='.$page,'-sOutputFile='.$output,$input]);
        $process->mustRun();
    }

    public static function linkDirectory(string $target,string $path): bool
    {
        self::check($path);
        if (!defined('UNIT_PRIVATE_TEMP') || dirname($target)!==UNIT_PRIVATE_TEMP ||
            realpath($target)!==$target || !is_dir($target)) throw new \LogicException('Expected private link target');
        if (!symlink($target,$path)) return false;
        self::$links[$path] = $target;
        return true;
    }

    public static function dateDirectory(string $path,int $time): bool
    {
        if (defined('UNIT_PRIVATE_TEMP') && dirname($path)===UNIT_PRIVATE_TEMP &&
            realpath($path)===$path && is_dir($path)) return touch($path,$time);
        $target = self::$links[$path] ?? null;
        if (!$target || !is_link($path) || realpath($path)!==$target || !is_dir($target))
            throw new \LogicException('Expected owned directory link');
        return touch($target,$time);
    }

    public static function remove(string $path, bool $quiet): bool
    {
        if ($quiet && isset(self::$issued[$path])) {
            // @unlink of a missing output returns false. Never unlink an existing entry here.
            if (@lstat($path)!==false) throw new \Error('Temporary name already exists');
            return false;
        }
        if (isset(self::$links[$path]) && is_link($path) && realpath(dirname($path))===dirname($path)) {
            unset(self::$links[$path]);
            return unlink($path);
        }
        // The application may have cleaned up its own file already.
        // What another process left in /tmp is not ours to delete either.
        if ($quiet && dirname($path)==='/tmp' && !self::recent($path)) return false;
        self::check($path);
        unset(self::$created[$path]);
        return $quiet ? @unlink($path) : unlink($path);
    }
}

function loadOperation(string $file,bool $base): mixed
{
    // Tests may switch app()['env'] to exercise production branches. The
    // configuration still names the environment the application booted in.
    if (\config('app.env')!=='testing') throw new \LogicException('Operation fixtures require a testing application');
    if (!preg_match('~^operations/[a-zA-Z0-9_-]+[.]php$~D',$file)) throw new \LogicException('Invalid operation name');
    $path=$base ? base_path('database/'.$file) : database_path($file);
    if (!is_file($path) || is_link($path) || realpath(dirname($path))!==realpath(database_path('operations')))
        throw new \LogicException('Invalid operation path');
    return (static fn($path)=>require $path)($path);
}

function loadMigration(string $file,bool $base=false): mixed
{
    if (\config('app.env')!=='testing') throw new \LogicException('Migration fixtures require a testing application');
    $path = $base ? base_path('database/'.$file) : database_path($file);
    if (!preg_match('~^migrations/(?:tenant/|central/)?[0-9]{4}_[a-zA-Z0-9_]+[.]php$~D',$file) || is_link($path) ||
        realpath(dirname($path))!==realpath(database_path('migrations')).substr(dirname($file),10)) throw new \LogicException('Invalid migration path');
    return require $path;
}

function testDiskPath(string $file): string
{
    // An application may work in the temporary directory of this worker instead.
    if (TemporaryFiles::owns($file)) return $file;
    $root = realpath(storage_path('framework/testing/disks'));
    $parent = realpath(dirname($file));
    if (!$root || !$parent || !str_starts_with($parent.'/', $root.'/') ||
        in_array(basename($file),['.','..'],true) || is_link($file)) throw new \LogicException('Expected test disk path');
    return $file;
}

// A file at the root of a local disk of the application, under a name only this case knows: a UUID.
function mintedDiskFile(string $file): bool
{
    if (!preg_match('/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}(?:[.][a-z0-9]+)?$/D',basename($file))) return false;
    $folder = realpath(dirname($file));
    foreach (\config('filesystems.disks') ?? [] as $disk) {
        if ($folder && ($disk['driver'] ?? null)==='local' && realpath($disk['root'] ?? '')===$folder) return true;
    }
    return false;
}

function removeFakeDiskFile(string $file): bool
{
    if (mintedDiskFile($file)) $file = realpath(dirname($file)).'/'.basename($file);
    else $file = testDiskPath($file);
    if (!is_file($file) || realpath($file)!==$file || stat($file)['nlink']!==1)
        throw new \LogicException('Expected regular file on testing disk');
    return unlink($file);
}

function removeTestingLink(string $file): bool
{
    testDiskPath(dirname($file).'/.guard');
    if (!is_link($file)) throw new \LogicException('Expected test symlink');
    return unlink($file);
}

function decodeBrowserBlob(string $encoded): string
{
    $bytes=base64_decode($encoded,true);
    if ($bytes===false) throw new \RuntimeException('Invalid recorded browser file');
    return $bytes;
}

// The object of a call that passes variables of the test. PHP would give a by-reference parameter the
// adapter's copy, and the test would not see what the method writes. $passed has the position or the name
// of each variable; a negative one is where an unpacked list starts, counted from -1.
function byValue(mixed $object, string $method, array $passed): mixed
{
    $real = $object;
    if ($object instanceof \Mockery\LegacyMockInterface) {
        // A mock writes nothing, but a partial one gives the class what the test does not expect.
        $real = $object->mockery_getExpectationsFor($method) ? null :
            (fn() => $this->_mockery_partial ?? ($this->_mockery_deferMissing ? $this->_mockery_parentClass : null))->call($object);
        // Mockery::mock(Some::class.'[get]') has the other methods of the class as they are.
        if (method_exists($object,$method) && (new \ReflectionMethod($object,$method))->class!==$object::class) $real = get_parent_class($object);
    }
    if ($real && method_exists($real,$method)) keepsVariables(new \ReflectionMethod($real,$method),$passed,is_object($real) ? $real::class : $real);
    return $object;
}

function byValueCall(\Closure $callable, array $passed): \Closure
{
    $function = new \ReflectionFunction($callable);
    if (!$function->isAnonymous() && ($class=$function->getClosureScopeClass()) && $class->hasMethod($function->name))
        keepsVariables($class->getMethod($function->name),$passed,($object=$function->getClosureThis()) ? $object::class : $class->name);
    return $callable;
}

// Only of the classes that a test may call for being of its packages or of its own namespaces.
// The compiler looks by itself at the variables that an object of App\ fills.
function keepsVariables(\ReflectionMethod $function, array $passed, string $of): void
{
    $class = $function->class;
    if ($function->isInternal() || !str_contains($class,'\\') || preg_grep('/^\\\\?(?:App|Tests|Illuminate|PestRustUnit)\\\\/',[$class,$of])) return;
    foreach ($function->getParameters() as $i=>$parameter) {
        if (!$parameter->isPassedByReference()) continue;
        foreach ($passed as $at) if ($at===$parameter->name || (is_int($at) &&
            ($at===$i || ($at>$i && $parameter->isVariadic()) || ($at<0 && ($i>=-1-$at || $parameter->isVariadic())))))
            throw new \Error("reference parameter of $class::{$function->name}");
    }
}

// getFile() is of more classes than those of errors: a file response answers with an object.
function throwingFile(mixed $file, string $test): mixed
{
    return is_string($file) && ((dirname($file)===__DIR__ && in_array(basename($file),['bindings.php','strict.php'],true)) ||
        dirname($file)===__DIR__.'/expressions') ? $test : $file;
}

function localSha256(string $path): string|false
{
    if (!stream_is_local($path) || str_contains($path,'://') || !is_file($path)) throw new \Error('Expected a local file');
    return hash_file('sha256',$path);
}

function localFileDigest(string $path): string|false
{
    if (!stream_is_local($path) || str_contains($path,'://') || !is_file($path)) throw new \Error('Expected a local file');
    return md5_file($path);
}

function optionalLocalFile(string $path): string|false
{
    if ($path==='' || str_contains($path,'://') || !stream_is_local($path)) throw new \Error('Expected local path');
    return is_file($path) ? @file_get_contents($path) : false;
}

function readLocalFile(string $path,int $offset = 0,?int $length = null): string|false
{
    if (!stream_is_local($path) || str_contains($path,'://') || !is_file($path)) throw new \Error('Expected a local file');
    return file_get_contents($path,false,null,$offset,$length);
}

function instanceMatches(mixed $value, mixed $type): bool
{
    if (!is_string($type) || (!class_exists($type) && !interface_exists($type))) {
        throw new \Error('Expected a known class or interface');
    }
    return $value instanceof $type;
}

function localPathState(mixed $path, bool $directory, string $access): array
{
    if (!is_string($path) || str_contains($path,'://') || str_contains($path,"\0")) {
        throw new \Error('Expected a local path string');
    }
    $exists = $directory ? is_dir($path) : file_exists($path);
    return [$exists, $exists && match ($access) {
        'read'=>is_readable($path),
        'write'=>is_writable($path),
        ''=>true,
    }];
}

// Pest checks validity before returning the decoded value. An invalid document
// fails the assertion at the call site, even inside a catch for JsonException.
function expectationJson(string $value): mixed
{
    try { return json_decode($value,true,512,JSON_THROW_ON_ERROR); }
    catch (\JsonException $error) {
        throw Registry::$failure = new \PHPUnit\Framework\ExpectationFailedException('Expected valid JSON: '.$error->getMessage());
    }
}

// An invalid subject is an error of the expectation. Report it to Rust instead of
// closing the worker's pipe, including for a negated expectation.
function invalidExpectation(string $type): never
{
    throw Registry::$failure = new \InvalidArgumentException("This expectation may only be used on a value of type [$type].");
}

function regexMatches(mixed $value, mixed $pattern): bool
{
    if (!is_string($value) || !is_string($pattern)) invalidExpectation('string');
    $result = preg_match($pattern,$value);
    if ($result===false) throw new \Error('Invalid regular expression');
    return $result===1;
}

// A helper can return a Livewire component, whose checks have the names of those of a response.
function mcpResponse(\Laravel\Mcp\Server\Testing\TestResponse|\Livewire\Features\SupportTesting\Testable $response): object
{
    return $response;
}

function textResponse(\Laravel\Mcp\Server\Testing\TestResponse|\Illuminate\Testing\TestResponse|\Livewire\Features\SupportTesting\Testable $response): object
{
    return $response;
}

function responseOk(mixed $response): bool
{
    if ($response instanceof \Laravel\Mcp\Server\Testing\TestResponse || $response instanceof \Livewire\Features\SupportTesting\Testable) {
        return $response->assertOk() === $response;
    }
    if ($response instanceof \Illuminate\Testing\PendingCommand) return successful($response)===true;
    return responseStatus($response) === 200;
}

// HTTP responses and pending Artisan commands both have assertSuccessful (and
// assertOk). On failure, return the HTTP status or Laravel's command message.
function successful(mixed $subject): bool|int|string
{
    if (!$subject instanceof \Illuminate\Testing\PendingCommand) {
        $status = responseStatus($subject);
        return $status>=200 && $status<300 ? true : $status;
    }
    try {
        $subject->assertSuccessful()->run();
    } catch (\PHPUnit\Framework\AssertionFailedError $failure) {
        return $failure->getMessage();
    }
    return true;
}

function mcpList(\Laravel\Mcp\Server\Testing\TestListResponse $response): object
{
    return $response;
}

function mailable(\Illuminate\Mail\Mailable $mail): \Illuminate\Mail\Mailable
{
    return $mail;
}

function httpResponse(\Illuminate\Testing\TestResponse|\Livewire\Features\SupportTesting\Testable $response): object
{
    return $response;
}

// PHP's == depends on the other operand. Laravel sorts array keys before
// encoding but does not descend into objects.
function assertObjectJson(array $actual, array $expected, bool $exact): void
{
    $json = new \Illuminate\Testing\AssertableJsonString($actual);
    if ($exact) $json->assertExact($expected);
    else $json->assertSubset($expected);
}

function componentUnderTest(\Livewire\Features\SupportTesting\Testable|\Illuminate\Testing\TestView|\Illuminate\Testing\TestComponent $component): object
{
    return $component;
}

function checkedCounter(object $fake, string $hash, \Closure $read): \Closure
{
    $file = (new \ReflectionClass($fake))->getFileName();
    if (!$file || hash_file('sha256',$file)!==$hash) throw new \Error('Counter source changed');
    return $read->bindTo($fake,$fake);
}

// Keep PHP's Unicode, ctype and filter semantics. Invalid input must not
// become a successful negative assertion.
function formatPredicate(string $method, mixed $value): bool
{
    if (in_array($method,['toBeUuid','toBeUlid','toBeIpAddress','toBeMacAddress',
        'toBeHostname','toBeDomain','toBeBase64','toBeHexadecimal'],true) && !is_string($value)) {
        throw new \TypeError("$method expects a string");
    }
    try { $text = (string)$value; }
    catch (\Error|\ErrorException $error) { throw Registry::$failure = $error; }
    return match ($method) {
        'toBeDigits'=>ctype_digit($text),
        'toBeAlpha'=>ctype_alpha($text),
        'toBeAlphaNumeric'=>ctype_alnum($text),
        'toBeLowercase'=>ctype_lower($text),
        'toBeUppercase'=>ctype_upper($text),
        'toBeSnakeCase'=>preg_match('~^[\p{Ll}_]+$~u',$text)===1,
        'toBeKebabCase'=>preg_match('~^[\p{Ll}-]+$~u',$text)===1,
        'toBeCamelCase'=>preg_match('~^\p{Ll}[\p{Ll}\p{Lu}]+$~u',$text)===1,
        'toBeStudlyCase'=>preg_match('~^\p{Lu}+\p{Ll}[\p{Ll}\p{Lu}]+$~u',$text)===1,
        'toBeUuid'=>preg_match('~^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$~iD',$text)===1,
        'toBeUlid'=>preg_match('~^[0123456789ABCDEFGHJKMNPQRSTVWXYZ]{26}$~',$text)===1,
        'toBeEmail'=>(bool)filter_var($text,FILTER_VALIDATE_EMAIL),
        'toBeUrl'=>(bool)filter_var($text,FILTER_VALIDATE_URL),
        'toBeIpAddress'=>(bool)filter_var($text,FILTER_VALIDATE_IP),
        'toBeMacAddress'=>(bool)filter_var($text,FILTER_VALIDATE_MAC),
        'toBeHostname'=>(bool)filter_var($text,FILTER_VALIDATE_DOMAIN,FILTER_FLAG_HOSTNAME),
        'toBeDomain'=>str_contains($text,'.') && filter_var($text,FILTER_VALIDATE_DOMAIN,FILTER_FLAG_HOSTNAME)!==false,
        'toBeSlug'=>!empty(trim((string)preg_replace('~[^0-9A-Za-z]+~','-',$text),'-')),
        'toBeHexadecimal'=>ctype_xdigit($text),
        'toBeBase64'=>($bytes = base64_decode($text,true))!==false && base64_encode($bytes)===$text,
    };
}

final class PredicateMismatch extends \Exception {}

function checkKeyFormat(iterable $values, string $format, \Closure $check, int $depth = 0): void
{
    if ($depth>512) throw new \RuntimeException('Key nesting exceeds 512 levels');
    foreach ($values as $key=>$item) {
        if (is_string($key)) $check(formatPredicate($format,$key));
        if (is_array($item)) checkKeyFormat($item,$format,$check,$depth+1);
    }
}

// Return the number of constraints actually evaluated, including the first
// failure on a negated compound check. Rust makes the pass/fail decision.
function valuePredicate(string $method, mixed $value, mixed ...$args): array
{
    $assert = \PHPUnit\Framework\Assert::class;
    if ($method==='toContainOnlyInstancesOf' && !is_iterable($value)) invalidExpectation('iterable');
    if ($method==='toHaveSameSize' && !is_countable($value) && !is_iterable($value)) invalidExpectation('countable|iterable');
    if (($method==='toHaveLength' && $value instanceof \Generator) ||
        ($method==='toHaveSameSize' && ($value instanceof \Generator || $args[0] instanceof \Generator))) {
        throw new \TypeError('Cannot count generators');
    }
    $count = 0;
    $check = static function (bool $ok, int $weight = 1) use (&$count): void {
        $count += $weight;
        if (!$ok) throw new PredicateMismatch();
    };
    $evaluate = static function (\PHPUnit\Framework\Constraint\Constraint $constraint, mixed $actual) use ($check): void {
        $check($constraint->evaluate($actual,'',true),count($constraint));
    };
    try {
        switch ($method) {
            case 'toHaveSnakeCaseKeys':
            case 'toHaveKebabCaseKeys':
            case 'toHaveCamelCaseKeys':
            case 'toHaveStudlyCaseKeys':
                checkKeyFormat($value,'toBe'.substr($method,6,-4),$check);
                break;
            case 'toBeList': $evaluate(new \PHPUnit\Framework\Constraint\IsList(),$value); break;
            case 'toBeCallable': $check(is_callable($value)); break;
            case 'toBeResource': $check(is_resource($value)); break;
            case 'toBeInfinite': $evaluate($assert::isInfinite(),$value); break;
            case 'toBeNan': $evaluate($assert::isNan(),$value); break;
            case 'toBeJson':
                $check(is_string($value));
                $evaluate($assert::isJson(),$value);
                break;
            case 'toBeBetween':
                foreach ($args as $bound) {
                    if (!is_int($bound) && !is_float($bound) && !$bound instanceof \DateTimeInterface) {
                        throw new \TypeError('Expected numeric or date bounds');
                    }
                }
                $evaluate($assert::greaterThanOrEqual($args[0]),$value);
                $evaluate($assert::lessThanOrEqual($args[1]),$value);
                break;
            case 'toHaveLength':
                if (!is_int($args[0])) throw new \TypeError('Expected integer length');
                if (is_string($value)) $check($args[0]===mb_strlen($value));
                elseif (is_iterable($value)) $evaluate(new \PHPUnit\Framework\Constraint\Count($args[0]),$value);
                elseif (is_object($value)) $evaluate(new \PHPUnit\Framework\Constraint\Count($args[0]),method_exists($value,'toArray') ? $value->toArray() : (array)$value);
                else throw Registry::$failure = new \BadMethodCallException('Expectation value length is not countable.');
                break;
            case 'toHaveSameSize': $evaluate(new \PHPUnit\Framework\Constraint\SameSize($args[0]),$value); break;
            case 'toContainOnlyInstancesOf': $evaluate(\PHPUnit\Framework\Constraint\TraversableContainsOnly::forClassOrInterface($args[0]),$value); break;
            case 'toMatchConstraint': guardedComparison(static fn()=>$evaluate($args[0],$value)); break;
            case 'toContainEqual':
                if (!is_iterable($value)) invalidExpectation('iterable');
                foreach ($args as $item) guardedComparison(static fn()=>$evaluate(new \PHPUnit\Framework\Constraint\TraversableContainsEqual($item),$value));
                break;
            case 'toHaveProperty':
            case 'toHaveProperties':
            case 'toMatchObject':
                if ($method==='toHaveProperty') {
                    $properties = [0=>$args[0]];
                } elseif ($method==='toMatchObject') {
                    if (!is_object($args[0]) && !is_array($args[0])) throw new \TypeError('Expected object or array');
                    $properties = (array)$args[0];
                } else {
                    if (!is_iterable($args[0])) throw new \TypeError('Expected iterable');
                    $properties = $args[0];
                }
                foreach ($properties as $key=>$expected) {
                    $compare = $method==='toMatchObject' || !is_int($key);
                    $name = $compare ? $key : $expected;
                    if ($method!=='toMatchObject') $check(is_object($value));
                    $check(property_exists($value,$name));
                    if ($compare) $check(equality($value->$name,'toEqual',$expected));
                    elseif ($method==='toHaveProperty' && count($args)===2) $check(equality($value->$name,'toEqual',$args[1]));
                }
                break;
            default: throw new \LogicException('Unknown expectation');
        }
        $matched = true;
    } catch (PredicateMismatch) {
        $matched = false;
    }
    return [$matched,$count];
}

function responseStatus(mixed $response): int
{
    if (!$response instanceof \Illuminate\Testing\TestResponse) throw new \RuntimeException('Expected a Laravel test response');
    return $response->getStatusCode();
}

function responseJson(mixed $response, ?string $key): mixed
{
    responseStatus($response);
    return $response->json($key);
}

// The longest text that travels as its repeated part, as in runtime.rs.
const MOST_REPEATED = 256<<20;

// Compare in bounded chunks so a failed candidate never copies the entire fixture.
function periodicString(string $value): ?string
{
    $size = strlen($value);
    foreach ([0,512] as $start) {
        $probe = substr($value,$start,1040);
        $width = strpos($probe,substr($probe,0,16),1);
        if ($width===false) continue;
        $block = substr($probe,0,$width);
        $chunk = str_repeat($block,intdiv(65536,$width));
        for ($offset=$start;$offset<$size;$offset+=strlen($chunk)) {
            $length = min(strlen($chunk),$size-$offset);
            if (substr_compare($value,$chunk,$offset,$length)!==0) continue 2;
        }
        return "p$size:".bin2hex(substr($value,0,$start)).':'.bin2hex($block).' ';
    }
    return null;
}

function token(array $words, int &$index, int $depth = 0): mixed
{
    // A document can have a content array and a node at every level.
    // Rust sends finite values. Keep a bound for malformed frames, separate
    // from the stricter recursion limit on potentially cyclic PHP results.
    if ($depth > 256 || !isset($words[$index])) throw new \RuntimeException('Invalid input');
    $word = $words[$index++];
    $data = substr($word,1);
    if ($word[0] === 'u') {
        if (!preg_match('/^[!-~]{1,512}$/D',$data)) throw new \RuntimeException('Invalid printable string');
        return $data;
    }
    if ($word[0] === 'b') {
        if (!preg_match('/^([a-f0-9]{2})([0-9]{4,9})$/D',$data,$run) || $run[2]<1024 || $run[2]>MOST_REPEATED) {
            throw new \RuntimeException('Invalid byte run');
        }
        return str_repeat(hex2bin($run[1]),(int)$run[2]);
    }
    if ($word[0] === 'p') {
        if (!preg_match('/^([0-9]{5,9}):([a-f0-9]{0,1024}):([a-f0-9]{2,2048})$/D',$data,$m) ||
            $m[1]<65536 || $m[1]>MOST_REPEATED || strlen($m[2])%2 || strlen($m[3])%2) {
            throw new \RuntimeException('Invalid periodic string');
        }
        $head = hex2bin($m[2]);
        $block = hex2bin($m[3]);
        return $head.str_pad('',(int)$m[1]-strlen($head),$block);
    }
    if ($word[0] === 'a') {
        $items = [];
        for ($i=0; $i<(int)$data; ++$i) {
            $key = token($words,$index,$depth+1);
            $items[$key] = token($words,$index,$depth+1);
        }
        return $items;
    }
    return match ($word[0]) {
        'c'=>callback((int)$data),
        'r'=>FixtureStreams::get((int)$data),
        'o'=>FixtureEnvironment::resolve(Registry::held((int)$data)),
        'n'=>null, 't'=>true, 'f'=>false, 'i'=>(int)$data,
        'd'=>unpack('E',hex2bin($data))[1], 's'=>hex2bin($data),
        default=>throw new \RuntimeException('Unknown type'),
    };
}

function encode(mixed $value, int $depth = 0): string
{
    if ($depth > 64) throw new \RuntimeException('Nested result');
    if (is_string($value) && strlen($value)<=512 && preg_match('/^[!-~]+$/D',$value)) {
        return 'u'.$value.' ';
    }
    if (is_string($value) && ($size=strlen($value))>=1024 && $size<=MOST_REPEATED && strspn($value,$value[0])===$size) {
        return 'b'.bin2hex($value[0]).$size.' ';
    }
    if (is_string($value) && strlen($value)>=65536 && strlen($value)<=MOST_REPEATED) {
        $compact = periodicString($value);
        if ($compact!==null) return $compact;
    }
    if (is_resource($value)) {
        return 'r'.get_resource_id(FixtureStreams::adopt($value)).' ';
    }
    if (is_object($value)) {
        $id = Registry::handle($value);
        Registry::$objects[$id] = $value;
        if ($value::class===\PhpToken::class) {
            return "k$id i$value->id ".encode($value->text)."i$value->line i$value->pos ".($value->isIgnorable() ? 't ' : 'f ');
        }
        return $value instanceof \Illuminate\Testing\TestResponse ? testResponse($value,$id) : "o$id ";
    }
    if (is_array($value)) {
        $out = 'a'.count($value).' ';
        foreach ($value as $key=>$v) $out .= encode($key,$depth+1).encode($v,$depth+1);
        return $out;
    }
    return match (true) {
        $value === null=>'n ', $value === true=>'t ', $value === false=>'f ',
        is_int($value)=>"i$value ", is_float($value)=>'d'.bin2hex(pack('E',$value)).' ',
        is_string($value)=>'s'.bin2hex($value).' ',
        default=>throw new \RuntimeException('Unsupported service result'),
    };
}

// Rust asserts on a response by itself, so the first mention carries its contents.
function testResponse(\Illuminate\Testing\TestResponse $response, int $id): string
{
    static $sent = new \WeakMap;
    $base = $response->baseResponse;
    // followingRedirects() follows the final GET with another createTestResponse().
    // Keep the outer handle for PHP, but serialize the underlying HTTP response.
    while ($base instanceof \Illuminate\Testing\TestResponse) $base = $base->baseResponse;
    if (isset($sent[$response]) || !$base instanceof \Symfony\Component\HttpFoundation\Response) return "o$id ";
    $sent[$response] = true;
    $headers = [];
    foreach ($base->headers->all() as $name=>$values) $headers[$name] = (string)($values[0] ?? '');
    $body = $base instanceof \Symfony\Component\HttpFoundation\StreamedResponse ||
        $base instanceof \Symfony\Component\HttpFoundation\BinaryFileResponse ? null : (string)$base->getContent();
    return "h$id ".encode([$base->getStatusCode(),$headers,$body]);
}

// The steps that Rust names itself, for requests, models and the database. Their ids
// start at 2^62, above those of the PHP snippets.
// A question about the rows: with rust_data, Rust asks it on the same connection. LARAVEL_TESTING_RS_DATA_CHECK
// asks both and says where they differ.
function rowsOf(int $step, array $args, \Closure $php): mixed
{
    if (!\class_exists(RustData::class,false)) return $php();
    $rust = RustData::read($step,$args);
    if (!$rust) return $php();
    if (!\getenv('LARAVEL_TESTING_RS_DATA_CHECK')) return $rust[0];
    $answer = $php();
    if ($answer!==$rust[0]) RustData::note('differs',\is_string($args[0]) ? $args[0] : $args[0]::class,'PHP says '.\var_export(\is_object($answer) ? $answer::class : $answer,true).' and Rust '.\var_export(\is_object($rust[0]) ? $rust[0]::class : $rust[0],true),'reads');
    return $answer;
}

// The rows that a helper function of the tests makes. $php is the same step, for what stays in PHP.
function rowsMade(string $code, array $args, bool $strict, \Closure $php): mixed
{
    if (!\class_exists(RustData::class,false)) return $php();
    // `$factory->create()` of a factory that an earlier step gave.
    if ($code[0]==="\1") {
        if (!$kept = RustData::kept($code,$args)) return $php();
        [$code,$args] = $kept;
    }
    $step = $code;
    $made = RustData::create($code,$args,$strict);
    if ($made!==null) return $made[0];
    // Part of the step has run in PHP already.
    if ($code===$step) return $php();
    $steps = expression($code,$strict,true);
    return \str_contains($code,"\2") ? inTest($steps)($args) : $steps($args);
}

// A factory that the test keeps: its rows are of a later step.
function rowsLater(string $code, array $args, mixed $factory): mixed
{
    if (\class_exists(RustData::class,false) && $factory instanceof \Illuminate\Database\Eloquent\Factories\Factory) RustData::later($code,$args,$factory);
    return $factory;
}

// A step after which PHP makes the rows, such as Event::fake().
function rowsHeard(\Closure $php): mixed
{
    if (\class_exists(RustData::class,false)) RustData::heard();
    return $php();
}

function testingStep(int $step, array $args): mixed
{
    $test = context();
    switch ($step) {
        case 0:
            [$method,$uri,$kind,$data,$headers,$user,$guard] = $args;
            if ($user!==null) $test->actingAs($user,$guard);
            return $kind==='json' ? $test->json($method,$uri,$data,$headers)
                : $test->{strtolower($method)}($uri,...($method==='GET' ? [$headers] : [$data,$headers]));
        case 2: return rowsOf($step,$args,static fn()=>databaseHas(...$args));
        case 3: return rowsOf($step,$args,static fn()=>databaseQuery(...$args)->count());
        case 4: return rowsOf($step,$args,static fn()=>databaseHas($args[0],[],null));
        case 5: return (string)$args[0];
        case 6:
            [$resource,$parts,$method,$uri,$user,$guard] = $args;
            if ($user!==null) $test->actingAs($user,$guard);
            // The builder is protected in laravel-json-api's trait.
            $request = (fn()=>$this->jsonApi())->call($test);
            // Its text parameters accept what a test file without strict types gives them.
            $plain = static fn($value)=>is_scalar($value) || $value instanceof \Stringable ? (string)$value : $value;
            if ($resource!==null) $request->expects($plain($resource));
            foreach ($parts as [$name,$values]) {
                if (in_array($name,['includePaths','sort','withHeader','accept','contentType'],true)) $values = array_map($plain,$values);
                $request->$name(...$values);
            }
            return $request->{strtolower($method)}($plain($uri));
        case 7:
            [$response,$method,$values] = $args;
            apiResponse($response)->$method(...$values);
            return null;
        case 20:
            [$code,$given] = [$args[0],\array_slice($args,2)];
            // Only the runner of a suite with rust_data has it.
            if (\class_exists(RustData::class,false) && ($made = RustData::create($code,$given,$args[1]))!==null) return $made[0];
            // A whole factory comes here when Rust refused it.
            $steps = expression($code,$args[1],\preg_match('/^\\\\?[\w\\\\]+::factory\(.*->(?:create|createOne|createMany)\([^()]*(?:\([^()]*\)[^()]*)*\)$/s',$code)===1);
            $answer = static fn(): mixed => (\str_contains($code,"\2") ? inTest($steps) : $steps)($given);
            return \class_exists(RustData::class,false) && RustData::asks($code) ? rowsOf($step,[$code,$args[1],...$given],$answer) : $answer();
        case 21:
            try { return holds(...$args); }
            catch (\ErrorException $error) { throw Registry::$failure = $error; }
    }
    throw new \Error('Unknown testing step');
}

// The parameter that a closure of Rust changes: PHP and Rust see the same `value`.
function sharedValue(mixed &$value): \stdClass
{
    $slot = new \stdClass;
    $slot->value = &$value;
    return $slot;
}

// What a method returns, and its arguments as it left them, since it can take them by reference.
function invokeWith(\ReflectionMethod $method, ?object $object, array $values): array
{
    $all = [];
    foreach ($values as &$value) $all[] = &$value;
    unset($value);
    $result = $method->invokeArgs($object,$all);
    return [$result,$values];
}

function callWith(object $object, string $method, array $values): array
{
    $all = [];
    foreach ($values as &$value) $all[] = &$value;
    unset($value);
    $result = $object->$method(...$all);
    return [$result,$values];
}

// An expression of a test, as testing.rs's Php writes it: the byte 1 is each argument in turn and
// the byte 2 the test. A test repeats few of them, so each one compiles once per process.
function expression(string $code, bool $strict, bool $refused = false): \Closure
{
    static $known = [];
    return $known[$strict][$refused][$code] ??= (static function () use ($code,$strict,$refused): \Closure {
        // Laravel's once() remembers nothing for evaluated code, and tells calls apart by the variables
        // that the closure uses: each value has its own. Mockery's ->once() does not matter.
        $once = \preg_match('/(?<![>:\w$])once\(/',$code)===1;
        $argument = 0;
        $count = \substr_count($code,"\1");
        $php = \preg_replace_callback("/[\1-\3]/",static function ($m) use (&$argument,$once,$count): string {
            if ($m[0]==="\2") return 'context()';
            // A function takes the values that it uses.
            if ($m[0]==="\3") return $once ? \implode(',',\array_map(static fn($i)=>"\$_arg_$i",\range(0,$count-1))) : '$args';
            return $once ? '$_arg_'.$argument++ : '$args['.$argument++.']';
        },$code);
        if (\class_exists(RustData::class,false)) $php = RustData::inside($php,$strict,$refused);
        $values = $once ? "\\extract(\$args,EXTR_PREFIX_ALL,'_arg'); " : '';
        // A job passed to dispatch() can be serialized long after this step.
        // Laravel reads its source from the start line of the closure. Keep
        // the outer adapter function off that line and out of the payload.
        $job = \preg_match('/^\((?:static )?(?:fn|function)\(\)/',$code)===1;
        if ($job) $php = "\n".$php;
        $php = ($strict ? 'declare(strict_types=1);' : '').'namespace PestRustUnit; return static function (array $args): mixed { '.$values.'return '.$php.'; };';
        // The application can open the file where an exception starts, and evaluated code has none.
        return $job || $once || \preg_match('/\(throw |Exception|Error/',$php) ? expressionFile($php) : eval($php);
    })();
}

function expressionFile(string $php): \Closure
{
    $file = __DIR__.'/expressions/'.\hash('xxh128',$php).'.php';
    if (!\is_file($file)) {
        @\mkdir(\dirname($file));
        // Another process can be writing the same one.
        $new = $file.'.'.\getmypid();
        \file_put_contents($new,"<?php\n".$php);
        \rename($new,$file);
    }
    return require $file;
}

// What an assignment to an array in a variable of Rust leaves in it.
function withEntry(mixed $items, array $keys, mixed $value): mixed
{
    switch (\count($keys)) {
        case 1: $items[$keys[0]] = $value; return $items;
        case 2: $items[$keys[0]][$keys[1]] = $value; return $items;
        case 3: $items[$keys[0]][$keys[1]][$keys[2]] = $value; return $items;
    }
    $entry = &$items;
    foreach ($keys as $key) $entry = &$entry[$key];
    $entry = $value;
    return $items;
}

function withItem(mixed $items, array $keys, mixed $value): mixed
{
    $entry = &$items;
    foreach ($keys as $key) $entry = &$entry[$key];
    $entry[] = $value;
    return $items;
}

function withoutEntry(mixed $items, array $keys): mixed
{
    switch (\count($keys)) {
        case 1: unset($items[$keys[0]]); return $items;
        case 2: unset($items[$keys[0]][$keys[1]]); return $items;
        case 3: unset($items[$keys[0]][$keys[1]][$keys[2]]); return $items;
        case 4: unset($items[$keys[0]][$keys[1]][$keys[2]][$keys[3]]); return $items;
    }
    $last = \array_pop($keys);
    $entry = &$items;
    foreach ($keys as $key) {
        if (!isset($entry[$key])) return $items;
        $entry = &$entry[$key];
    }
    unset($entry[$last]);
    return $items;
}

// PHPUnit's "greater than or equal". Its equality is not that of PHP: the text "10.0" is not "10", nor an object 1.
function atLeast(mixed $a, mixed $b): bool
{
    if ($a===$b) return true;
    if ((\is_int($a) || \is_float($a)) && (\is_int($b) || \is_float($b))) return $a>=$b;
    if (\is_string($a) && \is_string($b)) return $a>$b;
    return $a>$b || (new \PHPUnit\Framework\Constraint\IsEqual($b))->evaluate($a,'',true);
}

// The matchers of Pest that need PHP for these operands. $want is a list for those with two.
function holds(mixed $subject, string $method, mixed $want): bool
{
    switch ($method) {
        case 'toContain': return containsValue($subject,$want);
        case 'toHaveCount':
            if (!is_countable($subject) && !is_iterable($subject)) invalidExpectation('countable|iterable');
            return (new \PHPUnit\Framework\Constraint\Count($want))->evaluate($subject,'',true);
        case 'toBeEmpty': return $subject instanceof \EmptyIterator || (\is_countable($subject) && \count($subject)===0);
        case 'toBeIterable': return \is_iterable($subject);
        case 'toMatch': return regexMatches($subject,$want);
        case 'toBeInstanceOf': return instanceMatches($subject,$want);
        case 'toEqual':
        case 'toEqualCanonicalizing': return equality($subject,$method,$want);
        case 'toEqualWithDelta': return equality($subject,$method,...$want);
        case 'toHaveKeyWith': return keyEquals($subject,...$want);
        case 'toBeGreaterThan': return (static fn(int|float|string|\DateTimeInterface $b)=>$subject>$b)($want);
        case 'toBeLessThan': return (static fn(int|float|string|\DateTimeInterface $b)=>$subject<$b)($want);
        case 'toBeGreaterThanOrEqual': return (static fn(int|float|string|\DateTimeInterface $b)=>atLeast($subject,$b))($want);
        case 'toBeLessThanOrEqual': return (static fn(int|float|string|\DateTimeInterface $b)=>atLeast($b,$subject))($want);
        default: return formatPredicate($method,$subject);
    }
}

// Pull one entry at a time so the loop body runs before the next yield.
// A pair preserves duplicate keys and distinguishes null elements from exhaustion.
function iteration(\Traversable $source): \Closure
{
    $pairs = (static function () use ($source) {
        foreach ($source as $key=>$value) yield [$key,$value];
    })();
    return Registry::iterating(static function () use ($pairs): ?array {
        static $started = false;
        if ($started) $pairs->next();
        $started = true;
        return $pairs->current();
    },$source);
}

function reply(string $data): void
{
    if (Registry::$fatal) throw new \Error('The bridge already failed: '.Registry::$fatal->getMessage(),0,Registry::$fatal);
    if (!Registry::$output) throw new \Error('A closure of the test ran after its case ended');
    $data .= "\n";
    for ($i = 0; $i < strlen($data); $i += $written) {
        $written = fwrite(Registry::$output,substr($data,$i));
        if (!$written) throw new \Error('Rust client disconnected');
    }
}

// Service callbacks may themselves call another service before returning.
function callback(int $id): \Closure
{
    $callback = static function (...$arguments) use ($id) {
        if (Registry::$idle) throw Registry::$fatal = new \LogicException('A request called a closure of the test while Rust drives its page');
        $borrowed=[];
        $late = Registry::$late!==null;
        if ($late) ++Registry::$late;
        try {
            foreach ($arguments as $argument) {
                if (is_resource($argument) && ($key=FixtureStreams::borrow($argument))!==null) $borrowed[]=$key;
            }
            $request = "? $id ";
            foreach ($arguments as $argument) $request .= encode($argument);
            reply($request);
            while (($line = fgets(Registry::$input)) !== false) {
                if (str_starts_with($line,'! ')) {
                    $words = explode(' ',trim($line));
                    $i = 1;
                    $exception = token($words,$i);
                    if (!$exception instanceof \Throwable || $i !== count($words)) throw new \Error('Invalid callback exception');
                    throw $exception;
                }
                if (str_starts_with($line,'= ')) {
                    $words = explode(' ',trim($line));
                    $i = 1;
                    return token($words,$i);
                }
                try {
                    dispatch($line);
                } catch (\Throwable $e) {
                    // Rust got no answer. The application may catch this and go on,
                    // so the next frame has to repeat it instead of losing the order.
                    Registry::$fatal ??= $e;
                    throw $e;
                }
            }
            throw new \Error('Rust callback disconnected');
        } finally {
            foreach ($borrowed as $key) FixtureStreams::release($key);
            if ($late && --Registry::$late===0) Registry::weaken();
        }
    };
    Registry::$callbacks ??= new \WeakMap;
    Registry::$callbacks[$callback] = true;
    return $callback;
}

// Run the callbacks Laravel's tearDown runs first, while Rust still serves
// the closures a test registered. tearDown later finds none left.
function teardown(?\Throwable $failure = null): void
{
    $context = Registry::$context;
    try {
        if (Registry::$leaving) Project::leave();
    } catch (\Throwable $error) {
        $failure ??= $error;
    }
    if ($context instanceof \Illuminate\Foundation\Testing\TestCase) {
        $cleanup = (function (): ?\Throwable {
            if (!$this->app) return null;
            $this->callBeforeApplicationDestroyedCallbacks();
            $this->beforeApplicationDestroyedCallbacks = [];
            $failure = $this->callbackException;
            $this->callbackException = null;
            return $failure;
        })->call($context);
        $failure ??= $cleanup;
        // Rust drives the page without asking PHP how its requests went.
        if (Registry::$rustPage) $failure ??= Registry::$server?->unhandled();
    }
    if ($failure) {
        reply("! ".encode([$failure::class,...array_values(class_parents($failure)),...array_values(class_implements($failure))]).encode($failure->getMessage()).encode($failure));
        return;
    }
    reply(encode(null));
}

// The raw frame contains arguments before the application's error reporter
// can redact them. Keep this extra copy out of exception traces.
function dispatch(#[\SensitiveParameter] string $line): void
{
    $words = explode(' ',trim($line));
    // A cast would run binding 0 for a frame that is out of step.
    $catchesAssertion = str_starts_with($words[0],'+');
    $binding = $catchesAssertion ? substr($words[0],1) : $words[0];
    if (!ctype_digit($binding)) throw new \Error('Unexpected frame: '.substr($line,0,80));
    $args = [];
    $index = 1;
    while ($index < count($words)) $args[] = token($words,$index);
    try {
        if (function_exists(__NAMESPACE__.'\collectWhenFull')) collectWhenFull();
        Registry::$browserSync?->beforeService();
        $id = (int)$binding;
        $result = $id>=1<<62 ? testingStep($id-(1<<62),$args) : invokeService($id,$args);
        Registry::$browserSync?->afterService($result);
    } catch (\Throwable $e) {
        // A caller expecting an exception needs the assertion object. Keep the usual diagnostic for uncaught assertions.
        if ($e!==Registry::$failure && ($e->getFile() === __FILE__ || $e instanceof Stopped ||
            (!$catchesAssertion && $e instanceof \PHPUnit\Framework\AssertionFailedError))) throw $e;
        reply("! ".encode([$e::class,...array_values(class_parents($e)),...array_values(class_implements($e))]).encode($e->getMessage()).encode($e));
        return;
    }
    reply(encode($result));
}

// Keep superglobal snapshots inside the worker. Only opaque handles cross the bridge.
final class FixtureEnvironment
{
    private static ?\WeakMap $options=null;

    public static function option(string $name,string $setting): mixed
    {
        $value=\env($name,\config($setting));
        if (empty($value)) return $value;
        $key=new \stdClass;
        self::$options ??= new \WeakMap;
        self::$options[$key]=$value;
        return $key;
    }

    public static function resolve(object $key): mixed
    {
        return self::$options[$key] ?? $key;
    }

    private static ?object $application = null;

    // Change only the container label on an already booted testing app.
    // Never switch configuration, connections or the process environment.
    public static function applicationLabel(string $label): void
    {
        $app = \app();
        if (!defined('UNIT_PRIVATE_TEMP') || !preg_match('/^[\w.-]{1,40}$/D',$label) ||
            (self::$application===null ? $app['env']!=='testing' : self::$application!==$app)) {
            throw new \LogicException('Expected an isolated testing application');
        }
        self::$application = $app;
        $app['env'] = $label;
    }

    private static ?\WeakMap $snapshots = null;
    private static array $original = [];
    private static array $executables = [];
    private static int $handlers = 0;
    private static ?string $timezone = null;
    private static ?string $numericLocale = null;

    public static function timezone(string $zone): bool
    {
        if (!defined('UNIT_PRIVATE_TEMP')) throw new \LogicException('Expected an isolated timezone');
        self::$timezone ??= date_default_timezone_get();
        return date_default_timezone_set($zone);
    }

    public static function numericLocale(string ...$names): string|false
    {
        if (!defined('UNIT_PRIVATE_TEMP')) throw new \LogicException('Expected an isolated locale');
        if (self::$numericLocale===null) {
            $saved = setlocale(LC_NUMERIC,'0');
            if ($saved===false) throw new \LogicException('Missing numeric locale');
            self::$numericLocale = $saved;
        }
        return setlocale(LC_NUMERIC,...$names);
    }

    public static function trap(\Closure $handler,int $levels=E_DEPRECATED): void
    {
        set_error_handler($handler,$levels);
        ++self::$handlers;
    }

    public static function restoreHandler(): bool
    {
        if (!self::$handlers) throw new \LogicException('Unpaired error handler');
        --self::$handlers;
        return restore_error_handler();
    }

    public static function executable(string $path): bool
    {
        TemporaryFiles::check($path);
        $source = readLocalFile($path);
        // Only a fixture printing a literal or just exiting, optionally failing.
        // No substitution or external commands.
        if (!preg_match("~\\A#!/bin/sh\\n(?:sleep [0-9]|(?:echo|printf) '[^'\\r\\n]*'(?: >&2)?(?:; exit [01])?|exit [01])\\n\\z~D",$source)) {
            throw new \LogicException('Expected a local output fixture');
        }
        self::$executables[$path] = $source;
        return chmod($path,0755);
    }

    public static function probe(array $command): \Symfony\Component\Process\Process
    {
        if (!defined('UNIT_PRIVATE_TEMP') || !array_is_list($command) || count($command)<3 ||
            $command[0]!=='/usr/bin/env' || $command[1]!=='-i' || end($command)!=='/usr/bin/env')
            throw new \LogicException('Expected an empty starting environment');
        foreach (array_slice($command,2,-1) as $entry) {
            if (!is_string($entry) || !preg_match('/^[A-Z][A-Z_0-9]*=[^\x00\r\n]*$/D',$entry) ||
                !in_array(explode('=',$entry,2)[0],['HOME','USER','PATH','TEST_PROBE',
                    'ANTHROPIC_AUTH_TOKEN','ANTHROPIC_API_KEY','CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC',
                    'CLAUDE_CODE_MAX_RETRIES','CLAUDE_CONFIG_DIR','DISABLE_AUTOUPDATER','DISABLE_ERROR_REPORTING',
                    'DISABLE_TELEMETRY'],true))
                throw new \LogicException('Invalid environment fixture');
        }
        return new \Symfony\Component\Process\Process($command);
    }

    public static function process(array $command): \Symfony\Component\Process\Process
    {
        if (!preg_match('/^[a-zA-Z0-9_-]+$/D',$command[0])) throw new \LogicException('Expected an isolated executable');
        // Without a fixture PATH, a test only describes a process, such as
        // the one behind a timeout. Never let that one start.
        if (!isset(Registry::$environment['PATH'])) {
            return new class($command) extends \Symfony\Component\Process\Process {
                public function start(?callable $callback = null, array $env = []): void
                {
                    throw new \LogicException('Expected an isolated executable search path');
                }
            };
        }
        $path = getenv('PATH').'/'.$command[0];
        TemporaryFiles::check($path);
        if (file_exists($path) && (self::$executables[$path] ?? null)!==readLocalFile($path)) {
            throw new \LogicException('Unregistered fixture executable');
        }
        $command[0] = $path;
        return new \Symfony\Component\Process\Process($command);
    }

    public static function key(string $name): string
    {
        // A credential of the host never reaches a test. One that is missing there, or that
        // the test itself installed, is only a name. So is a switch, such as ALLOW_PRIVATE_NETWORKS=false.
        if (!preg_match('/^[A-Za-z][A-Za-z0-9_]*$/D',$name) || (preg_match('/TOKEN|SECRET|PASSWORD|PRIVATE|CREDENTIAL|KEY/i',$name) &&
            ($value=Registry::$environment[$name] ?? getenv($name,true))!==false &&
            !in_array(strtolower((string)$value),['','0','1','true','false','on','off','yes','no'],true))) {
            throw new \LogicException('Expected a test variable');
        }
        return $name;
    }

    // Keep host values inside the adapter. A test can temporarily install a
    // literal fake, then restore the original without exporting it to Rust.
    public static function reserve(string $name): false
    {
        if (!array_key_exists($name,Registry::$environment)) Registry::$environment[$name]=getenv($name,true);
        return false;
    }

    public static function read(string $name): string|false
    {
        return getenv(self::key($name));
    }

    public static function put(string $setting): bool
    {
        if (array_key_exists($setting,Registry::$environment) &&
            (preg_match('/^[A-Z0-9_]+_TEST_SECRET$/D',$setting) || in_array($setting,['CODEX_HOME','ALL_PROXY'],true))) {
            $saved=Registry::$environment[$setting];
            return putenv($saved===false ? $setting : $setting.'='.$saved);
        }
        $name = self::key(explode('=',$setting,2)[0]);
        if ($name==='PATH' && !isset(Registry::$environment[$name])) {
            TemporaryFiles::check(substr($setting,5).'/.check');
        }
        return setTestEnvironment($setting);
    }

    public static function snapshot(string $name, ?array $keys=null): object
    {
        $handle = new \stdClass;
        self::$snapshots ??= new \WeakMap;
        self::$snapshots[$handle] = [$name,$keys===null ? $GLOBALS[$name] : array_intersect_key($GLOBALS[$name],$keys)];
        return $handle;
    }

    // Keep both the selected values and the untouched part of the bag in PHP.
    public static function overlay(string $name, array $keys, ?object $previous=null): void
    {
        foreach ($keys as $key=>$_) self::key($key);
        self::$original[$name] ??= $GLOBALS[$name];
        if (func_num_args()===2) {
            $GLOBALS[$name] = [...$GLOBALS[$name], ...$keys];
            return;
        }
        if ($previous===null || (self::$snapshots[$previous][0] ?? null)!==$name) throw new \LogicException('Mismatched environment snapshot');
        $GLOBALS[$name] = [...array_diff_key($GLOBALS[$name],$keys), ...self::$snapshots[$previous][1]];
    }

    public static function restore(string $name, object $snapshot): void
    {
        if ((self::$snapshots[$snapshot][0] ?? null)!==$name) throw new \LogicException('Mismatched environment snapshot');
        $GLOBALS[$name] = self::$snapshots[$snapshot][1];
    }

    // A literal fixture may simulate a credential. Never expose the previous
    // value to Rust or change the process environment.
    public static function literalFixture(string $bag, string $name, ?string $value): void
    {
        if (!preg_match('/^[A-Z][A-Z0-9_]*$/D',$name)) throw new \LogicException('Invalid fixture name');
        if (!in_array($bag,['_ENV','_SERVER'],true)) throw new \LogicException('Invalid fixture bag');
        self::$original[$bag] ??= $GLOBALS[$bag];
        if ($value===null) unset($GLOBALS[$bag][$name]);
        else $GLOBALS[$bag][$name] = $value;
    }

    public static function set(string $bag, string $key, string|int|null $value): void
    {
        self::$original[$bag] ??= $GLOBALS[$bag];
        self::key($key);
        if ($value===null) unset($GLOBALS[$bag][$key]);
        else $GLOBALS[$bag][$key] = $value;
    }

    public static function clear(): void
    {
        if (self::$application!==null) {
            self::$application['env'] = 'testing';
            self::$application = null;
        }
        if (self::$timezone!==null) date_default_timezone_set(self::$timezone);
        if (self::$numericLocale!==null) setlocale(LC_NUMERIC,self::$numericLocale);
        self::$timezone = self::$numericLocale = null;
        while (self::$handlers) self::restoreHandler();
        foreach (self::$original as $name=>$values) $GLOBALS[$name] = $values;
        self::$options = self::$snapshots = null;
        self::$original = self::$executables = [];
    }
}

// A reused worker must restore even a variable explicitly removed by a test.
function setTestEnvironment(string $setting): bool
{
    $name = explode('=', $setting, 2)[0];
    if (!array_key_exists($name,Registry::$environment)) Registry::$environment[$name] = getenv($name, true);
    return putenv($setting);
}

// What Rust sends next. While Rust drives the browser, the application answers the page in between. Rust reads
// nothing then: a closure of the test that a request called would answer another question.
// A page of PHP needs none of this. Its commands serve the application, with Rust waiting for them.
function nextLine(): string|false
{
    if (Registry::$rustPage) {
        Registry::$idle = true;
        try {
            while (!Registry::$server->serveUntil(Registry::$input,3600)) continue;
        } finally {
            Registry::$idle = false;
        }
    }
    return fgets(Registry::$input);
}

// Serve the application of the case from its own process, as Pest Browser does: see page-server.php.
function serveApplication(mixed $context): ?string
{
    if (!is_object($context) || !function_exists('app') || !\app()->bound('url') || !\app()->bound(\Illuminate\Contracts\Http\Kernel::class)) return null;
    require_once __DIR__.'/page-server.php';
    return (Registry::$server = new PageServer($context))->url;
}

// The origin of the server of this case, for a browser that Rust drives.
function caseServer(): string
{
    $url = Registry::$server?->url ?? serveApplication(context()) ?? throw new \LogicException('The bootstrap gives no Laravel application to serve');
    Registry::$rustPage = true;
    return $url;
}

// The path of a URL that the application generates, whatever origin the console gives it.
function applicationPath(string $url, ?string $server = null): string
{
    if (!preg_match('~^https?://~',$url)) {
        if (!str_starts_with($url,'/') || str_starts_with($url,'//')) throw new \LogicException("Expected a path or a URL of the application: $url");
        return $url;
    }
    foreach ([$server,function_exists('url') && \app()->bound('url') ? \url('/') : null] as $origin) {
        $origin = rtrim((string)$origin,'/');
        if ($origin!=='' && ($url===$origin || str_starts_with($url,$origin.'/') || str_starts_with($url,$origin.'?')))
            return '/'.ltrim(substr($url,strlen($origin)),'/');
    }
    throw new \LogicException("Expected a URL of the application: $url");
}

// Where the browser goes for a URL that the application generates: after a request by another host of this case's
// server, the whole URL of that host; a path is of the server's own.
function applicationAddress(string $url, ?string $server = null): string
{
    $of = parse_url((string)($server ?? Registry::$server?->url));
    $origin = function_exists('url') && \app()->bound('url') ? rtrim(\url('/'),'/') : '';
    $last = parse_url($origin);
    $isOther = isset($of['port'],$last['port'],$last['host']) && $last['port']===$of['port'] && $last['host']!==($of['host'] ?? null);
    return $isOther && ($url===$origin || str_starts_with($url,$origin.'/') || str_starts_with($url,$origin.'?')) ? $url : applicationPath($url,$server);
}

function mockExpectations(): int
{
    $mockery = class_exists(\Mockery::class) ? \Mockery::getContainer()->mockery_getExpectationCount() : 0;
    return $mockery + phpunitExpectations(Registry::$context);
}

// Translated bodies bypass TestCase::runBare(). Count registered expectations
// during the body, then verify every double even if other checks passed.
function phpunitExpectations(mixed $test, bool $verify = false): int
{
    if (!$test instanceof \PHPUnit\Framework\TestCase) return 0;
    $case = \PHPUnit\Framework\TestCase::class;
    if (property_exists($case,'mockObjectRegistry')) {
        // PHPUnit 13 moved the list to a registry.
        $registry = (new \ReflectionProperty($case,'mockObjectRegistry'))->getValue($test);
        $entries = (new \ReflectionProperty($registry,'mockObjects'))->getValue($registry);
    } else {
        $entries = (new \ReflectionProperty($case,'mockObjects'))->getValue($test);
    }
    $count = 0;
    foreach ($entries as $entry) {
        $mock = is_array($entry) ? $entry['mockObject'] : $entry;
        if ($verify) $mock->__phpunit_verify();
        elseif (method_exists($mock,'__phpunit_hasInvocationCountRule') ? $mock->__phpunit_hasInvocationCountRule() : $mock->__phpunit_hasMatchers()) ++$count;
    }
    return $count;
}

// The functions of the project's Pest.php that nobody loaded, for the classes of its tests. The adapter
// calls it after the bootstrap. A bootstrap whose test case needs them in setUp() calls it before.
function projectFunctions(): void
{
    foreach (['functions.php','functions-strict.php'] as $file) if (is_file(__DIR__.'/'.$file)) require_once __DIR__.'/'.$file;
}

// test() of Pest gives this test case to the project's classes, as in a test that Pest runs: test()->travelTo(...).
function testOfPest(mixed $context): void
{
    if (!$context instanceof \PHPUnit\Framework\TestCase || !class_exists(\Pest\TestSuite::class)) return;
    try { $suite = \Pest\TestSuite::getInstance(); }
    catch (\Pest\Exceptions\InvalidPestCommand) {
        // The bootstrap is no command of Pest, and getInstance() would run what its plugins do for one.
        $suite = new \Pest\TestSuite(method_exists(\Illuminate\Container\Container::class,'getInstance')
            && method_exists(\Illuminate\Container\Container::getInstance(),'basePath') ? \base_path() : (string)getcwd(),'tests');
        (new \ReflectionProperty($suite,'instance'))->setValue(null,$suite);
    }
    $suite->test ??= $context;
}

// Hold a failed verification until teardown so afterEach still runs.
function verifyPhpunitBody(object $context): ?\Throwable
{
    try { phpunitExpectations($context,true); }
    catch (\Throwable $error) { return $error; }
    return null;
}

function runSession(array $streams, mixed $context, bool $octane): void
{
    Registry::$snapshots = [];
    [Registry::$input, Registry::$output] = $streams;
    Registry::$context = $context;
    try {
        if (class_exists(BrowserPage::class,false) && !getenv('UNIT_BROWSER_URL') && ($url = serveApplication($context))!==null) {
            Registry::$environment['UNIT_BROWSER_URL'] = false;
            putenv("UNIT_BROWSER_URL=$url");
        }
        // Rust reads the handle of the context before the first answer, so $this costs it no call.
        $testCase = $context instanceof \PHPUnit\Framework\TestCase;
        $feature = $octane && $testCase && method_exists($context,'laravelTestingRsFeaturePhases');
        $handle = is_object($context) ? encode($context) : 'n ';
        $skip = $feature && $context->laravelTestingRsFeatureSkipReason!==null ? 'skip '.encode($context->laravelTestingRsFeatureSkipReason) : '';
        // A plain TestCase also needs the body boundary, without the Laravel hooks.
        $phases = $feature ? $context->laravelTestingRsFeaturePhases() : ($testCase ? 'fixture ' : '');
        reply('@ '.$phases.$handle.$skip);
        // PHPUnit looks for the test case on the call stack when comparing closures.
        $serve = static function () use ($octane,$feature,$context,$testCase): string|false {
            $pending = $testCase;
            $bodyError = null;
            while (($line = nextLine()) !== false) {
                if ($octane && $line === "finish\n") break;
                // The first cleanup request carries the body boundary. Verify
                // even expectations created by the last call of the body.
                if ($pending && (str_starts_with($line,'post ') || str_starts_with($line,'after ') || str_starts_with($line,'skip '))) {
                    [$phase,$line] = explode(' ',$line,2);
                    $keep = [];
                    if (str_starts_with($line,'@')) {
                        [$handles,$line] = explode(' ',substr($line,1),2);
                        $keep = explode(',',$handles);
                    }
                    $pending = false;
                    if ($feature) $context->laravelTestingRsAfterBody($phase==='post',$keep,$phase==='skip');
                    elseif ($phase==='post') $bodyError = verifyPhpunitBody($context);
                }
                if ($feature && in_array($line,["pre\n","teardown\n","skipped\n"],true)) {
                    try {
                        if ($line==="pre\n") $context->laravelTestingRsBeforeBody();
                        else $context->laravelTestingRsClose(passed:$line==="teardown\n",skipped:$line==="skipped\n");
                        if (Registry::$rustPage && $line==="teardown\n" && ($error=Registry::$server?->unhandled())) throw $error;
                        reply(encode(null));
                    } catch (\PHPUnit\Framework\SkippedTest|\PHPUnit\Framework\IncompleteTest $skip) {
                        reply(encode($skip->getMessage()));
                    } catch (\Throwable $error) {
                        reply("! ".encode([$error::class,...array_values(class_parents($error)),...array_values(class_implements($error))]).encode($error->getMessage()).encode($error));
                    }
                    continue;
                }
                if ($line === "teardown\n" || $line === "skipped\n") {
                    // Without afterEach, teardown itself is the first cleanup request.
                    if ($pending && $line==="teardown\n") $bodyError = verifyPhpunitBody($context);
                    $pending = false;
                    teardown($bodyError);
                    continue;
                }
                dispatch($line);
            }
            return $line;
        };
        $line = $testCase ? (function () use ($serve) { return $serve(); })->call($context) : $serve();
        if ($octane && $line === false) throw new \Error('Incomplete Octane task');
        foreach (Registry::$queryCounts as $counter) {
            if ($counter->expected !== $counter->actual) {
                throw new \RuntimeException("Expected {$counter->expected} database queries, observed {$counter->actual}".
                    implode('',array_map(static fn(string $sql): string=>"\n  ".mb_strimwidth(preg_replace('/\s+/',' ',$sql) ?? $sql,0,300,'…'),$counter->queries)));
            }
        }
        if (class_exists(\Mockery::class,false)) {
            if (getenv('UNIT_REPORT_MOCKERY')==='1' && ($container = \Mockery::getContainer())) {
                fwrite(STDERR,'Mockery expectations: '.$container->mockery_getExpectationCount().PHP_EOL);
            }
            if (!closuresRemain($octane)) \Mockery::close();
        }
    } finally {
        if (closuresRemain($octane)) {
            // What needs the application of the test cannot wait for endSteps().
            if (class_exists(ManualFactories::class,false)) ManualFactories::rollback();
            Registry::$browserSync = null;
            Registry::weaken();
        } else {
            releaseCase();
        }
    }
}

// The teardown of an Octane task runs after its session, and the application can still call a closure
// of the test there. Rust serves it, so what it may use has to wait for endSteps().
function closuresRemain(bool $octane): bool
{
    return $octane && (Registry::$callbacks?->count() ?? 0) > 0;
}

// What serveCase() runs after the teardown, one step at a time, with the applications that outlive it.
function endSteps(bool $passed, \Illuminate\Container\Container ...$apps): array
{
    return [
        // First: a stream that closes can call a listener, which may use anything else of the test.
        FixtureStreams::clear(...),
        // The teardown can call a mock or make one. After an error, an unmet one would hide it.
        static function () use ($passed): void { if ($passed && class_exists(\Mockery::class,false)) \Mockery::close(); },
        releaseCase(...),
        static function () use ($apps): void { foreach ($apps as $app) forgetClosures($app); },
        static function (): void {
            Registry::$input = Registry::$output = Registry::$callbacks = Registry::$late = null;
            Registry::$weak = [];
        },
    ];
}

// In Pest the application ends with the teardown. In a task Octane still resolves services and
// dispatches events afterwards: that must not reach a callback or a listener of the test.
function forgetClosures(\Illuminate\Container\Container $app): void
{
    // A closure the test registers is one that Rust runs, or one written in the generated code. Not one of
    // a class declared there: Eloquent registers the hooks of a model once per process.
    $own = static function (mixed $value): bool {
        if (!$value instanceof \Closure) return false;
        if (isset(Registry::$callbacks[$value])) return true;
        $closure = new \ReflectionFunction($value);
        return in_array($closure->getFileName(),[__DIR__.'/bindings.php',__DIR__.'/strict.php'],true) &&
            !str_contains($closure->getName(),'::');
    };
    $prune = static function (array $list) use (&$prune,$own): array {
        foreach ($list as $key=>$value) {
            if (is_array($value)) {
                $list[$key] = $prune($value);
                if ($value && !$list[$key]) unset($list[$key]);
            } elseif ($own($value)) {
                unset($list[$key]);
            }
        }
        return $list;
    };
    $events = (function () use ($prune): mixed {
        foreach (['reboundCallbacks','globalBeforeResolvingCallbacks','globalResolvingCallbacks','globalAfterResolvingCallbacks',
            'beforeResolvingCallbacks','resolvingCallbacks','afterResolvingCallbacks','afterResolvingAttributeCallbacks'] as $name)
            if (!empty($this->$name)) $this->$name = $prune($this->$name);
        return $this->instances['events'] ?? null;
    })->call($app);
    while ($events instanceof \Illuminate\Support\Testing\Fakes\EventFake) {
        (function () use ($prune): void {
            // An empty list would fake every event, those of Octane too.
            if ($this->eventsToFake) $this->eventsToFake = $prune($this->eventsToFake) ?: [static fn() => false];
            $this->eventsToDispatch = $prune($this->eventsToDispatch);
        })->call($events);
        $events = $events->dispatcher;
    }
    if ($events instanceof \Illuminate\Events\Dispatcher) (function () use ($prune): void {
        $this->listeners = $prune($this->listeners);
        $this->wildcards = $prune($this->wildcards);
        $this->wildcardsCache = [];
    })->call($events);
}

function releaseCase(): void
{
    foreach (Registry::$environment as $name=>$value) {
        putenv($value===false ? $name : "$name=$value");
    }
    if (class_exists(ManualFactories::class,false)) ManualFactories::rollback();
    FixtureEnvironment::clear();
    Registry::$environment = [];
    Registry::$queryCounts = [];
    Registry::$testGlobals = [];
    Registry::$browserSync = null;
    Registry::$objects = [];
    Registry::$context = null;
    FixtureCertificates::clear();
    FixtureJobs::$originals=[];
    if (class_exists(BrowserPage::class,false)) BrowserPage::closeAll();
    Registry::$server?->stop();
    Registry::$server = null;
    Registry::$rustPage = false;
    FixtureStreams::clear();
    TemporaryFiles::clear();
    FixtureBuffer::finish();
}

TemporaryFiles::observe(__DIR__);
if (!isset($octaneStream)) {
    $root = getenv('UNIT_CASE_TEMP');
    if ($root && $root===sys_get_temp_dir() && preg_match('/^unit-[0-9]+-[0-9]+$/D',basename($root)) &&
        realpath($root)===$root && !is_link($root)) define('UNIT_PRIVATE_TEMP',$root);
    $answers = getenv('UNIT_PROTOCOL_FD')==='3' ? fopen('php://fd/3','wb') : STDOUT;
    if (!$answers) throw new \RuntimeException('Cannot open the stream of the answers');
    putenv('UNIT_PROTOCOL_FD');
    unset($_ENV['UNIT_PROTOCOL_FD'],$_SERVER['UNIT_PROTOCOL_FD']);
    // `suite data`: Rust makes the rows of this case, on its connection.
    if ($data = getenv('LARAVEL_TESTING_RS_DATA_PHP')) {
        require_once $data;
        if ($project = getenv('LARAVEL_TESTING_RS_DATA_ROOT')) RustData::helpers($project);
    }
    try {
        $context = require $argv[1];
        projectFunctions();
        testOfPest($context);
        runSession([STDIN,$answers],$context,false);
    } catch (\Throwable $error) {
        // The handler that Laravel sets shows the error, and then PHP ends as if nothing happened:
        // a mock that nobody called, or another failure after the last step, would be a passed case.
        register_shutdown_function(static function (): void { exit(1); });
        throw $error;
    }
} elseif (!isset($reuseSession)) {
    // Older launchers run the adapter as part of the first include.
    runSession($octaneStream,$octaneContext,true);
}

function fixtureRow(string $class, string $method, string $hash, string $key, int $size): array
{
    if (!str_starts_with($class,'Tests\\Support\\Payloads\\')) throw new \LogicException('Expected an indexed fixture');
    $provider = new \ReflectionMethod($class,$method);
    $file = $provider->getFileName();
    if (!$file || !$provider->isPublic() || !$provider->isStatic() || $provider->getNumberOfParameters() ||
        $provider->getDeclaringClass()->getName()!==$class || hash_file('sha256',$file)!==$hash)
        throw new \LogicException('Fixture provider changed after discovery');
    $rows = $provider->invoke(null);
    $row = $rows[$key] ?? null;
    if (!is_array($row) || !array_is_list($row) || count($row)!==$size)
        throw new \LogicException('Unexpected fixture row shape');
    return $row;
}

function verifiedFake(object $object, string $class, string $hash): object
{
    $file = (new \ReflectionClass($object))->getFileName();
    if ($object::class!==$class || !$file || hash_file('sha256',$file)!==$hash)
        throw new \LogicException('Unexpected test double or changed assertion source');
    return $object;
}

function fakeField(object $object, string $field): mixed
{
    $property = new \ReflectionProperty($object,$field);
    if ($property->isStatic() || $property->getDeclaringClass()->getName()!==$object::class)
        throw new \LogicException('Expected an instance field on the test double');
    return $property->getValue($object);
}

function recordHistory(\Closure $append): callable
{
    $entries = new class($append) extends \ArrayObject {
        public function __construct(private \Closure $append) { parent::__construct(); }
        public function offsetSet(mixed $key, mixed $value): void
        {
            if ($key!==null) throw new \LogicException('Expected an appended transaction');
            ($this->append)($value);
        }
    };
    return \GuzzleHttp\Middleware::history($entries);
}

function pdfToolStatus(string $tool): int
{
    $path = getenv('PATH');
    if ($path===false) throw new \Error('Missing PATH for the PDF tool probe');
    foreach (explode(PATH_SEPARATOR,$path) as $dir) {
        $binary = ($dir==='' ? '.' : $dir).'/'.$tool;
        if (is_file($binary) && is_executable($binary)) return 0;
    }
    return 1;
}

function boundApplicationCall(string $scope,object $subject,string $method,array $args): mixed
{
    if (!$subject instanceof $scope || !str_starts_with($scope,'App\\') ||
        preg_match('/^(mock|should|__)/i',$method))
        throw new \LogicException('Expected an application operation');
    $ref=new \ReflectionMethod($scope,$method);
    if ($ref->isStatic() || !str_starts_with($ref->getDeclaringClass()->getName(),'App\\'))
        throw new \LogicException('Expected an application instance method');
    return \Closure::bind(fn()=>$this->{$method}(...$args),$subject,$scope)();
}

function applicationPredicate(object $service, string $method): \Closure
{
    $ref = new \ReflectionMethod($service,$method);
    $owner = $ref->getDeclaringClass()->getName();
    if (!$ref->isPublic() || $ref->isStatic() || (string)$ref->getReturnType()!=='bool' ||
        (!str_starts_with($owner,'App\\') && $owner!==\Filament\Actions\Action::class))
        throw new \Error('Expected an application predicate');
    return $ref->getClosure($service);
}

function makeFormRequest(string $class,string $uri,string $method): \Illuminate\Foundation\Http\FormRequest
{
    if (!is_subclass_of($class,\Illuminate\Foundation\Http\FormRequest::class))
        throw new \LogicException('Expected an application form request');
    return $class::create($uri,$method);
}

function fixtureStaticMethod(object|string $target,string $method): \Closure
{
    $class=new \ReflectionClass($target);
    $ref=$class->getMethod($method);
    if (!$ref->isPublic() || !$ref->isStatic() ||
        !($class->isAnonymous() || str_starts_with($class->getName(),'Database\\Seeders\\')))
        throw new \LogicException('Expected a static fixture method');
    return $ref->getClosure();
}

// The value of toMatchSnapshot() as Pest writes it, and what the snapshot has. The second of a test is __2.
function snapshotPair(mixed $value,string $name,int $before): array
{
    $json = static fn(mixed $data): string => json_encode($data,JSON_THROW_ON_ERROR|JSON_PRETTY_PRINT);
    $text = match (true) {
        is_string($value)=>$value,
        is_object($value) && method_exists($value,'toSnapshot')=>$value->toSnapshot(),
        is_object($value) && method_exists($value,'__toString')=>$value->__toString(),
        is_object($value) && method_exists($value,'toString')=>$value->toString(),
        $value instanceof \Illuminate\Testing\TestResponse=>$value->getContent(),
        is_array($value)=>$json($value),
        $value instanceof \Traversable=>$json(iterator_to_array($value)),
        $value instanceof \JsonSerializable=>$json($value->jsonSerialize()),
        is_object($value) && method_exists($value,'toArray')=>$json($value->toArray()),
        default=>throw new \LogicException('Expected an array, an object or a string'),
    };
    $number = Registry::$snapshots[$name] = (Registry::$snapshots[$name] ?? $before)+1;
    $file = \base_path($name.($number>1 ? "__$number" : '').'.snap');
    // Rust never writes one: Pest makes it, with --update-snapshots.
    if (!is_file($file)) throw new \LogicException("Snapshot is missing: $file");
    return array_map(static fn(string $text)=>strtr($text,["\r\n"=>"\n","\r"=>"\n"]),[$text,(string)file_get_contents($file)]);
}

function testFailure(string $message): never
{
    throw Registry::$failure = new \PHPUnit\Framework\AssertionFailedError($message);
}

function applicationGuard(object $service, string $method,string $returnType='void'): \Closure
{
    $ref = new \ReflectionMethod($service,$method);
    if (!$ref->isPublic() || $ref->isStatic() || ((string)$ref->getReturnType()!==$returnType && strtolower($method)!=='fail') ||
        !str_starts_with($ref->getDeclaringClass()->getName(),'App\\'))
        throw new \Error('Expected an application precondition');
    return $ref->getClosure($service);
}

function localImagePath(string $path): string
{
    if (!stream_is_local($path) || str_contains($path,'://') || !is_file($path)) throw new \Error('Expected a local image');
    return $path;
}

function applicationFunction(string $name, string $hash,string $scope=''): \Closure
{
    if ($scope!=='' && function_exists($scope.'\\'.$name)) throw new \LogicException('Shadowed application function');
    $function = new \ReflectionFunction($name);
    $path = $function->getFileName();
    if (!$path || hash_file('sha256',$path)!==$hash) throw new \LogicException('Application function changed: '.$name);
    return $function->getClosure();
}

function stringOffset(mixed $key): string
{
    if (!is_string($key) || !is_string(array_key_first([$key=>true])))
        throw new \Error('Expected a non-integer string key for unset');
    return $key;
}

function fakeMethod(object $object, string $method): \Closure
{
    $ref = new \ReflectionMethod($object,$method);
    if ($ref->isStatic() || $ref->getDeclaringClass()->getName()!==$object::class)
        throw new \LogicException('Expected an instance method on the test double');
    return $ref->getClosure($object);
}

// Read data from application resources without executing the PHP file.
function literalResourceDefaults(string $relative): array
{
    if (!preg_match('~^[A-Za-z0-9_-]+/[A-Za-z0-9_-]+\.defaults\.php$~D',$relative))
        throw new \LogicException('Expected resource defaults');
    $root = realpath(\resource_path());
    if (!$root || realpath($root.'/'.$relative)!==$root.'/'.$relative)
        throw new \LogicException('Expected local resource');
    $parser = (new \PhpParser\ParserFactory)->createForNewestSupportedVersion();
    $body = $parser->parse(readLocalFile($root.'/'.$relative));
    if (($body[0] ?? null) instanceof \PhpParser\Node\Stmt\Declare_ && !$body[0]->stmts &&
        count($body[0]->declares)===1 && (string)$body[0]->declares[0]->key==='strict_types') array_shift($body);
    if (count($body)!==1 || !$body[0] instanceof \PhpParser\Node\Stmt\Return_ ||
        !$body[0]->expr instanceof \PhpParser\Node\Expr\Array_) throw new \LogicException('Expected literal defaults');
    $result = [];
    foreach ($body[0]->expr->items as $item) {
        if (!$item || $item->byRef || $item->unpack || !$item->key instanceof \PhpParser\Node\Scalar\String_ ||
            !$item->value instanceof \PhpParser\Node\Scalar\String_) throw new \LogicException('Expected string defaults');
        $result[$item->key->value] = $item->value->value;
    }
    return $result;
}

// Read a frozen count map as data only. Do not execute a PHP include.
function literalBaseline(string $path): array
{
    $root = realpath(\base_path('tests/Support/Arch/Baselines'));
    $file = realpath($path);
    if (!$root || !$file || !str_starts_with($file,$root.'/') || !str_ends_with($file,'.php'))
        throw new \LogicException('Expected a local test baseline');
    $parser = (new \PhpParser\ParserFactory)->createForNewestSupportedVersion();
    $body = $parser->parse(readLocalFile($file));
    if (count($body)!==1 || !$body[0] instanceof \PhpParser\Node\Stmt\Return_ ||
        !$body[0]->expr instanceof \PhpParser\Node\Expr\Array_)
        throw new \LogicException('Expected a literal return array');
    $result = [];
    foreach ($body[0]->expr->items as $item) {
        if (!$item || $item->byRef || $item->unpack || !$item->key instanceof \PhpParser\Node\Scalar\String_ ||
            !$item->value instanceof \PhpParser\Node\Scalar\Int_)
            throw new \LogicException('Expected literal baseline counts');
        $result[$item->key->value] = $item->value->value;
    }
    return $result;
}

function readLocalLines(string $path,int $flags = 0): array|false
{
    if (!stream_is_local($path) || str_contains($path,'://') || !is_file($path) ||
        ($flags & ~(FILE_IGNORE_NEW_LINES | FILE_SKIP_EMPTY_LINES))) throw new \Error('Expected local text file');
    return file($path,$flags);
}

function schemaClass(mixed $class): string
{
    if (is_object($class)) $class = $class::class;
    if (!is_string($class) || !is_subclass_of($class,\LaravelJsonApi\Contracts\Schema\Schema::class))
        throw new \Error('Expected a JSON:API schema class');
    return $class;
}

// Read symbols and references from the application at execution time.
// This uses the underlying architecture parser, never the Pest plugin.
function applicationDependencies(string $class): array
{
    if (!preg_match('/^App(?:\\\\[A-Za-z_][A-Za-z_0-9]*)+$/D',$class))
        throw new \RuntimeException('Expected application class');
    return architectureFacts([[$class],[],false,null,['toUse'],false]);
}

function architectureFacts(array $filters,array ...$extra): array
{
    [$targets,$ignore,$classes,$parent,$methods,$enums] = $filters;
    $ignore=array_merge($ignore,...$extra);
    $uses = in_array('toUse',$methods,true);
    $interfaces = in_array('toImplement',$methods,true);
    $methodNames = in_array('toHaveMethod',$methods,true);
    if ($uses) \PHPUnit\Architecture\Services\ServiceContainer::init();
    $root = realpath(\app_path());
    if (!$root) throw new \RuntimeException('Application directory not found');
    $rows = [];
    foreach ($targets as $target) {
        $path = $root.'/'.str_replace('\\','/',substr($target,4));
        if (is_dir($path)) {
            $files = new \RecursiveIteratorIterator(new \RecursiveDirectoryIterator($path,\FilesystemIterator::SKIP_DOTS));
        } elseif (is_file($path.'.php')) {
            $files = [new \SplFileInfo($path.'.php')];
        } else throw new \RuntimeException("Missing architecture target $target");
        foreach ($files as $file) {
            if (!$file->isFile() || $file->isLink() || $file->getExtension()!=='php') continue;
            $name = 'App\\'.str_replace('/','\\',substr($file->getPathname(),strlen($root)+1,-4));
            foreach ($ignore as $prefix) if (str_starts_with($name,$prefix)) continue 2;
            $reflection = new \ReflectionClass($name);
            if ($reflection->getName()!==$name || realpath($reflection->getFileName())!==$file->getRealPath())
                throw new \RuntimeException("Architecture symbol does not match $name");
            $class = !$reflection->isTrait() && !$reflection->isInterface() && !$reflection->isEnum();
            if (($enums && !$reflection->isEnum()) || ($classes && !$class) || ($parent && !$reflection->isSubclassOf($parent))) continue;
            $dependencies = [];
            if ($uses) {
                $description = \PHPUnit\Architecture\Elements\ObjectDescription::make($file->getPathname());
                if (!$description || $description->name!==$name) throw new \RuntimeException("Cannot inspect $name");
                $dependencies = array_values(array_unique(iterator_to_array($description->uses)));
            }
            $traits=[];
            if (in_array('toUseTrait',$methods,true)) {
                for ($type=$reflection;$type;$type=$type->getParentClass()) {
                    foreach ($type->getTraits() as $trait) {
                        $traits[]=$trait->getName();
                        array_push($traits,...$trait->getTraitNames());
                    }
                }
            }
            $rows[] = [$name,$class,$reflection->isEnum(),$interfaces ? $reflection->getInterfaceNames() : [],
                $methodNames ? array_map(static fn($m)=>strtolower($m->name),$reflection->getMethods()) : [],$dependencies,$traits,
                in_array('toExtend',$methods,true) ? [$name,...array_values(class_parents($name)),...$reflection->getInterfaceNames()] : [],$target,
                symbolFacts($file->getPathname(),$reflection,$methods)];
        }
    }
    return $rows;
}

// What Pest looks at in one symbol, for the rules that need nothing else. Its conditions are Pest's own.
function symbolFacts(string $path,?\ReflectionClass $class,array $methods): array
{
    $facts = [];
    foreach ($methods as $method) {
        $held = match ($method) {
            'toUseStrictTypes'=>static fn()=>(bool)preg_match('/^<\?php\s*(\/\*[\s\S]*?\*\/|\/\/[^\r\n]*(?:\r?\n|$)|\s)*declare\s*\(\s*strict_types\s*=\s*1\s*\)\s*;/m',(string)file_get_contents($path)),
            'toBeFinal'=>static fn()=>$class && !$class->isEnum() && $class->isFinal(),
            'toBeAbstract'=>static fn()=>$class && $class->isAbstract(),
            'toBeReadonly'=>static fn()=>$class && !$class->isEnum() && $class->isReadOnly(),
            'toExtendNothing'=>static fn()=>$class && $class->getParentClass()===false,
            'toImplementNothing'=>static fn()=>$class && $class->getInterfaceNames()===[],
            'toBeInterface','toBeInterfaces'=>static fn()=>$class && $class->isInterface(),
            'toBeTrait','toBeTraits'=>static fn()=>$class && $class->isTrait(),
            'toHaveConstructor'=>static fn()=>$class && $class->hasMethod('__construct'),
            'toHaveDestructor'=>static fn()=>$class && $class->hasMethod('__destruct'),
            'toHavePropertiesDocumented'=>static fn()=>!$class || !array_filter(\Pest\Support\Reflection::getPropertiesFromReflectionClass($class),
                static fn($property)=>(!$class->isEnum() || !in_array($property->name,['value','name'],true)) &&
                    realpath($property->getDeclaringClass()->getFileName() ?: '/')===realpath($path) && !$property->isPromoted() && $property->getDocComment()===false),
            'toHaveMethodsDocumented'=>static fn()=>!$class || !array_filter(\Pest\Support\Reflection::getMethodsFromReflectionClass($class),
                static fn($method)=>(!$class->isEnum() || !in_array($method->name,['from','tryFrom','cases'],true)) &&
                    realpath($method->getFileName() ?: '/')===realpath($path) && $method->getDocComment()===false),
            default=>null,
        };
        if ($held) $facts[$method] = $held();
    }
    return $facts;
}

// Return the projected facts for each rule. Keep comparisons and
// assertion failures in Rust, including namespace dependency checks.
function presetFacts(array $rules): array
{
    $root = realpath(\app_path());
    if (!$root || !is_dir($root)) throw new \LogicException('Expected application root');
    \PHPUnit\Architecture\Services\ServiceContainer::init();
    $groups = [];
    foreach ($rules as $id=>[$scope,$ignore,$classes,$op,$expected,$negative]) {
        $groups[$id] = [$op,$expected,$negative,[]];
    }
    $matches = static function(string $name,array $prefixes): bool {
        foreach ($prefixes as $prefix) {
            if ($prefix===$name || str_starts_with($name,$prefix.'\\')) return true;
        }
        return false;
    };
    $files = new \RecursiveIteratorIterator(new \RecursiveDirectoryIterator($root,\FilesystemIterator::SKIP_DOTS));
    $seen = 0;
    foreach ($files as $file) {
        if (!$file->isFile() || $file->isLink() || $file->getExtension()!=='php') continue;
        $path = $file->getPathname();
        $name = 'App\\'.str_replace('/','\\',substr($path,strlen($root)+1,-4));
        $applicable = [];
        foreach ($rules as $id=>[$scope,$ignore]) {
            if ($matches($name,$scope) && !$matches($name,$ignore)) $applicable[] = $id;
        }
        if (!$applicable) continue;
        $description = \PHPUnit\Architecture\Elements\ObjectDescription::make($path);
        if (!$description) continue;
        $name = $description->name;
        $ref = $description->reflectionClass ?? null;
        $class = $ref && !$ref->isTrait() && !$ref->isEnum() && !$ref->isInterface();
        $uses = null;
        ++$seen;
        foreach ($applicable as $id) {
            [$scope,$ignore,$classes,$op] = $rules[$id];
            if (!$matches($name,$scope) || $matches($name,$ignore) || ($classes && !$class)) continue;
            if ($op==='toUse') {
                if ($uses===null) {
                    $uses = iterator_to_array($description->uses);
                    $finder = new \PhpParser\NodeFinder;
                    foreach ($finder->find($description->stmts,static fn($node)=>in_array($node->getType(),
                        ['Expr_Clone','Expr_Empty','Expr_Eval','Expr_Exit','Expr_Isset','Expr_Print'],true)) as $node) {
                        $uses[] = $node instanceof \PhpParser\Node\Expr\Exit_ ?
                            ($node->getAttribute('kind')===\PhpParser\Node\Expr\Exit_::KIND_DIE ? 'die':'exit') :
                            strtolower(substr($node->getType(),5));
                    }
                    $uses = array_values(array_unique($uses));
                }
                $result = $uses;
            } elseif (($symbol=symbolFacts($path,$ref,[$op])) && $op!=='toBeTraits') $result = $symbol[$op];
            elseif (!$ref) continue;
            else $result = match ($op) {
                'toBeTraits'=>$ref->isTrait(),
                'toBeEnums'=>$ref->isEnum(),
                'toBeClasses'=>$class,
                'toHaveSuffix'=>$name,
                'toImplement'=>$ref->getInterfaceNames(),
                'toExtend'=>array_values(class_parents($name)),
                'toHaveMethod'=>array_map(static fn($m)=>$m->name,$ref->getMethods()),
                'toHaveAttribute'=>array_map(static fn($a)=>$a->getName(),$ref->getAttributes()),
                'toHavePublicMethodsBesides'=>declaredPublicMethods($ref),
                default=>throw new \LogicException('Unknown preset operation'),
            };
            $groups[$id][3][$name] = $result;
        }
    }
    if (!$seen) throw new \LogicException('Empty application source tree');
    return $groups;
}

function declaredPublicMethods(\ReflectionClass $ref): array
{
    $names = [];
    foreach ($ref->getTraits() as $trait) {
        foreach ($trait->getMethods(\ReflectionMethod::IS_PUBLIC) as $method) $names[$method->name] = true;
    }
    $out = [];
    foreach ($ref->getMethods(\ReflectionMethod::IS_PUBLIC) as $method) {
        if ($method->getDeclaringClass()->name===$ref->name && !isset($names[$method->name])) $out[] = $method->name;
    }
    return $out;
}
