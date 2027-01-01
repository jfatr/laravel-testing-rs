<?php
declare(strict_types=1);

// Asks Pest for the class that each test file runs in: its test case and its traits, for the contexts
// map (cargo laravel-test suite contexts). From the application root, with APP_ENV=testing:
//   php contexts.php ANSWERS.json ALL.json FILES.json
//     Ask for the test files of FILES.json, or for the ones of ALL.json when it is empty, and write what it answers.
// `suite` keeps the answers and writes the map (Answers in suite.rs). A change here asks for all again.
namespace PestRustUnit\Contexts;

use Dom;
use FilesystemIterator;
use Pest;
use Pest\TestSuite;
use PhpParser;
use PHPUnit;
use RecursiveDirectoryIterator;
use RecursiveIteratorIterator;
use ReflectionClass;
use ReflectionNamedType;
use ReflectionProperty;
use ReflectionType;
use ReflectionUnionType;
use Symfony;

// What php.ini loads before is of the machine.
$prepended=get_included_files();
require_once dirname(__DIR__).'/unit/classes.php';

[,$target,$all,$input]=$argv+[1=>null,null,null];
if (!$input) {
    fwrite(STDERR,"Usage: contexts.php ANSWERS ALL FILES\n");
    exit(2);
}
$root=getcwd();
require $root.'/vendor/autoload.php';
$suite=TestSuite::getInstance($root,'tests');
$kernel=Pest\Kernel::boot($suite,new Symfony\Component\Console\Input\ArrayInput([]),new Symfony\Component\Console\Output\NullOutput);
// The browser filter starts a Playwright server when it registers the first
// test. Discovery only needs its metadata, even on a host without Node.
if (property_exists(Pest\Browser\Plugin::class,'booted')) Pest\Browser\Plugin::$booted = true;
$configuration=array_find(['phpunit.xml','phpunit.dist.xml','phpunit.xml.dist'],static fn($name)=>is_file("$root/$name")) ?? 'phpunit.xml';
(new PHPUnit\TextUI\Configuration\Builder)->build(['phpunit','-c',"$root/$configuration"]);
[$input,$all]=array_map(static fn($file)=>json_decode(file_get_contents($file),true,flags:JSON_THROW_ON_ERROR),[$input,$all]);

if (file_put_contents($target,json_encode(answers($suite,$root,"$root/$configuration",$input,$all),JSON_THROW_ON_ERROR))===false) exit(1);

// What Pest says of each test file, by its path. $files: empty for all.
function answers(TestSuite $suite, string $root, string $configuration, array $files, array $all): array
{
    $registered=new ReflectionProperty($suite->tests,'uses');
    // Before loading them: a change while Pest works leaves an answer that shows as old.
    $sums=$elsewhere=$classes=[];
    $load=static function (array $files) use ($suite, $root, $registered, &$sums, &$elsewhere, &$classes): void {
        // Loading a file declares its tests and does not run them. Pest reads the file name from this loader.
        foreach ($files as $file) {
            $own=[$root.'/'.$file=>true];
            $before=array_diff_key($registered->getValue($suite->tests),$own);
            $sums[$file]=hash_file('sha256',$root.'/'.$file);
            try { $classes[$file]=(new PHPUnit\Runner\TestSuiteLoader)->load($root.'/'.$file); }
            catch (PHPUnit\Runner\Exception) {} // No tests, or an abstract class.
            if (array_diff_key($registered->getValue($suite->tests),$own)!==$before) $elsewhere[$file]=true;
        }
    };
    // A test case or a trait of it that another test file declares: what changes there changes this one too.
    $follow=static function () use ($root, $all, &$elsewhere, &$classes): void {
        foreach ($classes as $class) {
            $uses=static function (ReflectionClass $of) use (&$uses): array {
                $found=[$of];
                foreach ([...array_filter([$of->getParentClass()]),...$of->getTraits()] as $one) array_push($found,...$uses($one));
                return $found;
            };
            foreach ($class ? array_slice($uses($class),1) : [] as $one) {
                $file=str_replace($root.'/','',(string)$one->getFileName());
                if (in_array($file,$all,true) && $one->getFileName()!==$class->getFileName()) $elsewhere[$file]=true;
            }
        }
    };
    ob_start();
    $load($files ? array_filter($files,static fn($file)=>is_file($root.'/'.$file)) : $all);
    $follow();
    // One that gives uses() to other files can change the answer for any of them.
    if ($elsewhere) $load(array_values(array_diff($all,array_keys($sums))));
    $follow();
    ob_end_clean();
    ksort($sums,SORT_STRING);

    $uses=$registered->getValue($suite->tests);
    // phpunit.xml leaves some groups out of the suite, such as load tests.
    $ignored=array_map(static fn($group)=>$group->textContent,
        iterator_to_array((new Dom\XPath(Dom\XMLDocument::createFromFile($configuration)))->query('/phpunit/groups/exclude/group'),false));
    $answers=$copies=$properties=$sources=[];
    foreach ($sums as $file=>$sum) {
        $answers[$file]=['sha256'=>$sum,'elsewhere'=>isset($elsewhere[$file])];
        if (!$case=$suite->tests->get($root.'/'.$file)) {
            $class=$classes[$file] ?? null;
            // A PHPUnit class is its own test case.
            if ($class && !$class->isAbstract() && $class->isSubclassOf(PHPUnit\Framework\TestCase::class) && $class->getFileName()===$root.'/'.$file)
                $answers[$file]+=['class'=>true,'base'=>$class->getName(),'excluded'=>excludedMethods($class,$ignored)];
            else $answers[$file]['phpunit']=true;
            continue;
        }
        $excluded=[];
        foreach ($case->methods as $description=>$method) {
            $groups=$method->groups;
            foreach ($method->attributes as $attribute)
                if ($attribute->name===PHPUnit\Framework\Attributes\Group::class) array_push($groups,...$attribute->arguments);
            if (array_intersect($groups,$ignored)) $excluded[]=(string)$description;
        }
        $base=null;
        $traits=$local=[];
        foreach ($uses as $path=>[$types]) {
            if ($path!==$root.'/'.$file && !(is_dir($path) && str_starts_with($root.'/'.$file,$path.'/'))) continue;
            foreach ($types as $type) {
                // PHP's own name: uses() can have other capitals.
                if (class_exists($type)) $base=(new ReflectionClass($type))->getName();
                elseif (!preg_match("/(^|\\\\)Pest\\\\/",$type)) $traits[(new ReflectionClass($type))->getName()]=true; // Not the plugins.
            }
        }
        $traits=$base ? array_keys($traits) : [];
        // Tests\CreatesApplication has the method that the runner's trait has: it goes in a class before it.
        $first=array_values(array_filter($traits,static fn($trait)=>method_exists($trait,'createApplication')));
        $traits=array_values(array_diff($traits,$first));
        foreach ($traits as $trait) {
            $declared=(string)(new ReflectionClass($trait))->getFileName();
            if (!str_ends_with($declared,'Test.php')) continue;
            [$text,$names]=$copies[$declared]??=localDeclarations($declared);
            // The map cannot copy one that is declared inside something else.
            if (!in_array($trait,$names,true)) continue;
            $local[$trait]=$source=str_replace($root.'/','',$declared);
            $sources[$source]??=['sha256'=>$sums[$source] ?? hash_file('sha256',$declared),'traits'=>$names,'text'=>$text];
        }
        $answers[$file]+=['base'=>$base,'properties'=>$base ? $properties[$base]??=openProperties($base) : [],
            'first'=>$first,'traits'=>$traits,'local'=>(object)$local,'excluded'=>$excluded];
    }
    return ['files'=>(object)$answers,'sources'=>(object)$sources,'read'=>(object)readFiles($root,$sums)];
}

// The PHP of the project that loading the tests read, besides the test files: the class of a constant or of a parent can
// change the groups and the properties of an answer.
function readFiles(string $root, array $sums): array
{
    global $prepended;
    $read=[];
    foreach (array_diff(get_included_files(),$prepended) as $file) {
        $file=realpath($file);
        if (!$file || str_starts_with($file,dirname(__DIR__).'/')) continue;
        for ($base=$root.'/',$up='';!str_starts_with($file,$base);$base=rtrim(dirname($base),'/').'/') $up.='../';
        $path=$up.substr($file,strlen($base));
        if (isset($sums[$path]) || preg_match('~(^|/)vendor/|^(storage|bootstrap/cache)/~',$path)) continue;
        // One that changed meanwhile is asked for again.
        clearstatcache();
        $read[$path]=(filectime($file) ?: PHP_INT_MAX)>$_SERVER['REQUEST_TIME'] ? '' : hash_file('sha256',$file);
    }
    ksort($read,SORT_STRING);
    return $read;
}

// The tests of a class in the groups that phpunit.xml excludes, by the name of their method.
function excludedMethods(ReflectionClass $class, array $ignored): array
{
    $groups=static function (ReflectionClass|ReflectionMethod $of): array {
        preg_match_all('/@group\s+(\S+)/',(string)$of->getDocComment(),$found);
        foreach ($of->getAttributes(PHPUnit\Framework\Attributes\Group::class) as $attribute) $found[1][]=$attribute->getArguments()[0];
        return $found[1];
    };
    if (!$ignored) return [];
    $all=array_intersect($groups($class),$ignored);
    return array_values(array_map(static fn($method)=>phpunitTestName($method->getName()),array_filter($class->getMethods(ReflectionMethod::IS_PUBLIC),
        static fn($method)=>$all || array_intersect($groups($method),$ignored))));
}

// Rust reads test properties from outside the class, such as the $user a TenantTestCase keeps protected.
function openProperties(string $base): array
{
    $open=[];
    foreach ((new ReflectionClass($base))->getProperties(ReflectionProperty::IS_PROTECTED) as $property)
        if (!$property->isStatic() && !$property->isReadOnly() && $property->hasType() && !$property->hasDefaultValue() &&
            str_starts_with($property->getDeclaringClass()->getName(),'Tests\\'))
            $open[]=typeName($property->getType()).' $'.$property->getName();
    return $open;
}

function typeName(ReflectionType $type): string
{
    if ($type instanceof ReflectionNamedType)
        return ($type->allowsNull() && $type->getName()!=='mixed' && $type->getName()!=='null' ? '?' : '').
            ($type->isBuiltin() ? '' : '\\').$type->getName();
    $glue=$type instanceof ReflectionUnionType ? '|' : '&';
    return implode($glue,array_map(static fn($part)=>ltrim(typeName($part),'?'),$type->getTypes()));
}

// A trait declared inside a test file has no autoloader. Copy its imports, constants and the
// trait itself. The translated test brings its own functions. Also gives the names of its traits.
function localDeclarations(string $file): array
{
    $printer=new PhpParser\PrettyPrinter\Standard;
    $out='';
    $names=[];
    try { $tree=is_file($file) ? (new PhpParser\ParserFactory)->createForHostVersion()->parse(file_get_contents($file)) : []; }
    catch (PhpParser\Error) { $tree=[]; }
    foreach ($tree as $node) {
        $namespace=$node instanceof PhpParser\Node\Stmt\Namespace_ ? ($node->name?->toString() ?? '') : '';
        $kept=array_filter($node instanceof PhpParser\Node\Stmt\Namespace_ ? $node->stmts : [$node],static fn($stmt)=>
            $stmt instanceof PhpParser\Node\Stmt\Use_ || $stmt instanceof PhpParser\Node\Stmt\GroupUse ||
            $stmt instanceof PhpParser\Node\Stmt\Const_ || $stmt instanceof PhpParser\Node\Stmt\Trait_);
        if ($kept) $out.="namespace $namespace {\n".$printer->prettyPrint(array_values($kept))."\n}\n";
        foreach ($kept as $stmt) if ($stmt instanceof PhpParser\Node\Stmt\Trait_) $names[]=ltrim($namespace.'\\'.$stmt->name,'\\');
    }
    return [$out,$names];
}
