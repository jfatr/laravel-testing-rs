<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Identifier};
use PhpParser\Node;
use PhpParser\NodeVisitorAbstract;

require_once __DIR__.'/migrate.php';

// Inspect every call even if an earlier statement failed translation. The
// inventory never retains argument text or evaluates application source.
final class BrowserInventory extends NodeVisitorAbstract
{
    public array $rows=[];
    private array $locals=[];
    private array $stack=[];
    private string $owner='';
    private array $owners=[];
    private array $callbackPages=[];

    private function kind(E $x): ?string
    {
        if (called($x,['visit'])) return 'page';
        if ($x instanceof E\Variable && is_string($x->name)) return $this->locals[$x->name] ?? null;
        if ($x instanceof E\PropertyFetch && $x->var instanceof E\Variable && $x->var->name==='this' &&
            $x->name instanceof Identifier && (string)$x->name==='page') return 'page';
        if ($x instanceof E\New_ && $x->class instanceof Node\Name && isset($x->args[0]->value) &&
            $this->kind($x->args[0]->value)==='page') return 'object';
        if (!$x instanceof E\MethodCall || !$x->name instanceof Identifier) return null;
        $method=(string)$x->name;
        if (browserContextCall($x) && $method==='playwrightPage') return 'driver';
        $base=$this->kind($x->var);
        if (!$base) return null;
        if ($base==='object') return $base;
        if ($method==='page') return 'driver';
        if (in_array($method,['locator','first','nth','last'],true)) return 'locator';
        if (in_array($method,[...BrowserCompiler::READS,'url'],true)) return null;
        return $base;
    }

    // Probe the actual emitter with an isolated receiver. Do not invent values
    // for variables, class constants or expressions that require the caller.
    private function probe(E\MethodCall $call, string $kind): string
    {
        $compiler=new BrowserCompiler(null);
        $compiler->begin([],new E\Closure(),[]);
        $tab=new E\Variable('screen');
        $op=clone $call;
        $op->var=match ($kind) {
            'driver'=>new E\MethodCall($tab,'page'),
            'locator'=>new E\MethodCall($tab,'locator',[new Node\Arg(new Node\Scalar\String_('#item'))]),
            default=>$tab,
        };
        $value=static function(E $arg): string {
            must($arg instanceof Node\Scalar\String_ || $arg instanceof Node\Scalar\Int_ ||
                $arg instanceof Node\Scalar\Float_ || ($arg instanceof E\ConstFetch &&
                in_array(strtolower((string)$arg->name),['true','false','null'],true)),$arg,'caller value');
            return 'Null';
        };
        try {
            $visit=new E\FuncCall(new Node\Name('visit'),[new Node\Arg(new Node\Scalar\String_('/'))]);
            $compiler->action(new E\Assign($tab,$visit),$value,[]);
            $method=(string)$op->name;
            if (in_array($method,['locator','page','first','last','nth'],true)) {
                $op=new E\Assign(new E\Variable('handle'),$op);
            } elseif (in_array($method,[...BrowserCompiler::READS,'url'],true)) {
                $service=static fn()=>throw new DomainException('requires application context');
                $lines=[];
                return $compiler->value($op,$value,$service,$lines)!==null ? 'emitted' : 'needs_context';
            }
            return $compiler->action($op,$value,[])!==null ? 'emitted' : 'needs_context';
        } catch (DomainException) {
            return 'needs_context';
        }
    }

    public function enterNode(Node $x): void
    {
        if ($x instanceof Node\FunctionLike) {
            $this->stack[]=[$this->locals,$this->owner];
            if ($x instanceof T\ClassMethod || $x instanceof T\Function_) {
                $this->locals=[];
                $this->owner=(string)$x->name;
            } elseif ($x instanceof E\Closure) {
                // A regular closure imports only its use list. Arrow functions
                // capture by value implicitly. Both can shadow a captured page.
                $captured=[];
                foreach ($x->uses as $use) {
                    $name=$use->var->name;
                    if (is_string($name) && isset($this->locals[$name])) $captured[$name]=$this->locals[$name];
                }
                $this->locals=$captured;
            }
            foreach ($x->getParams() as $p) {
                if (!$p->var instanceof E\Variable || !is_string($p->var->name)) continue;
                $type=$p->type instanceof Node\NullableType ? $p->type->type : $p->type;
                $types=$type instanceof Node\UnionType ? $type->types : [$type];
                if (isset($this->callbackPages[spl_object_id($p)]) || array_filter($types,static fn($type)=>$type instanceof Node\Name &&
                    in_array($type->getLast(),['PendingAwaitablePage','AwaitableWebpage','Webpage'],true))) {
                    $this->locals[$p->var->name]='page';
                } else unset($this->locals[$p->var->name]);
            }
        }
        if (called($x,['test','it'])) {
            $this->owners[]=$this->owner;
            $this->owner='test@'.$x->getStartLine();
        }
        if (!$x instanceof E\MethodCall || !$x->name instanceof Identifier) return;
        $method=(string)$x->name;
        $kind=$this->kind($x->var);
        if (!$kind && browserContextCall($x)) $kind='helper';
        if (!$kind) return;
        if ($kind==='page' && in_array($method,['withKeyDown','withinFrame'],true)) {
            $callback=$x->args[1]->value ?? null;
            if (($callback instanceof E\ArrowFunction || $callback instanceof E\Closure) && isset($callback->params[0])) {
                $this->callbackPages[spl_object_id($callback->params[0])]=true;
            }
        }
        $status=match($kind) {
            'helper'=>'project',
            'object'=>'page_object',
            default=>in_array($method,['page','locator','unstrict','first','last','nth','url','text','press','click','fill',
                'assertSee','assertDontSee','assertPathIs','assertUrlIs','assertVisible','assertMissing',
                'assertEnabled','assertDisabled','navigate','wait','pressAndWaitFor','waitForText','assertRoute','withKeyDown','withinFrame','keyDown','keyUp',
                ...BrowserCompiler::ACTIONS,...BrowserCompiler::READS],true)
                ? $this->probe($x,$kind) : 'review',
        };
        $this->rows[]=['line'=>$x->getStartLine(),'owner'=>$this->owner,'receiver'=>$kind,
            'method'=>$method,'status'=>$status];
    }

    public function leaveNode(Node $x): void
    {
        if ($x instanceof E\Assign && $x->var instanceof E\Variable && is_string($x->var->name)) {
            $this->locals[$x->var->name]=$this->kind($x->expr);
        }
        if ($x instanceof Node\FunctionLike) [$this->locals,$this->owner]=array_pop($this->stack);
        if (called($x,['test','it'])) $this->owner=array_pop($this->owners);
    }
}

function auditBrowserOperations(string $directory): array
{
    global $parser;
    $root=realpath($directory);
    if (!$root || !is_dir($root)) throw new InvalidArgumentException('Invalid browser directory');
    $files=$counts=$errors=$sources=[];
    foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($root,FilesystemIterator::SKIP_DOTS)) as $path) {
        if ($path->isLink() || !$path->isFile() || $path->getExtension()!=='php') continue;
        $name=substr($path->getPathname(),strlen($root)+1);
        $visitor=new BrowserInventory;
        try {
            $source=file_get_contents($path->getPathname());
            if ($source===false) throw new RuntimeException('read error');
            (new PhpParser\NodeTraverser($visitor))->traverse($parser->parse($source) ?? []);
        } catch (Throwable $e) {
            $errors[$name]=get_class($e);
            continue;
        }
        $sources[$name]=hash('sha256',$source);
        $files[$name]=$visitor->rows;
        foreach ($visitor->rows as $row) {
            $group=$row['status'];
            $key=$row['method'];
            $counts[$group][$key]=($counts[$group][$key] ?? 0)+1;
        }
    }
    ksort($files);
    ksort($sources);
    ksort($counts);
    ksort($errors);
    foreach ($counts as &$group) { ksort($group); arsort($group); }
    return ['version'=>1,'total'=>count($files),'errors'=>$errors,'counts'=>$counts,'sources'=>$sources,'files'=>$files];
}

if (realpath($argv[0])===__FILE__) {
    if ($argc!==3) { fwrite(STDERR,"Usage: browser-audit BROWSER_DIRECTORY NEW_REPORT.json\n"); exit(1); }
    $report=auditBrowserOperations($argv[1]);
    saveNew($argv[2],json_encode($report,JSON_THROW_ON_ERROR|JSON_PRETTY_PRINT)."\n");
    echo json_encode(['files'=>$report['total'],'errors'=>count($report['errors']),'review'=>$report['counts']['review'] ?? []])."\n";
    exit($report['errors'] ? 2 : 0);
}
