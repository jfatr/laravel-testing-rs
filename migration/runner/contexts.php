<?php
declare(strict_types=1);

// Asks Pest for the class that each test file runs in: its test case and its traits, for the contexts
// map (cargo laravel-test suite contexts). From the application root, with APP_ENV=testing:
//   php contexts.php ANSWERS.json [FILES.json]
//     Ask for these test files, or for all of them, and write what it answers.
// `suite` keeps the answers and writes the map (Answers in suite.rs). A change here asks for all again.
use Pest\TestSuite;

[,$target,$input]=$argv+[1=>null,null];
if (!$target) exit("Usage: contexts.php ANSWERS [FILES]\n");
$root=getcwd();
require $root.'/vendor/autoload.php';
$suite=TestSuite::getInstance($root,'tests');
$kernel=Pest\Kernel::boot($suite,new Symfony\Component\Console\Input\ArrayInput([]),new Symfony\Component\Console\Output\NullOutput);
(new PHPUnit\TextUI\Configuration\Builder)->build(['phpunit','-c',$root.'/phpunit.xml']);
$input=$input ? json_decode(file_get_contents($input),true,flags:JSON_THROW_ON_ERROR) : [];

if (file_put_contents($target,json_encode(answers($suite,$root,$input),JSON_THROW_ON_ERROR))===false) exit(1);

// What Pest says of each test file, by its path. $files: empty for all.
function answers(TestSuite $suite, string $root, array $files): array
{
    $all=[];
    // Browser tests run in their own runner.
    foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($root.'/tests',FilesystemIterator::SKIP_DOTS)) as $file)
        if (str_ends_with((string)$file,'Test.php') && !str_starts_with((string)$file,$root.'/tests/Browser/'))
            $all[]=substr((string)$file,strlen($root)+1);
    sort($all,SORT_STRING);
    $registered=new ReflectionProperty($suite->tests,'uses');
    // Before loading them: a change while Pest works leaves an answer that shows as old.
    $sums=$elsewhere=[];
    $load=static function (array $files) use ($suite, $root, $registered, &$sums, &$elsewhere): void {
        // Loading a file declares its tests and does not run them. Pest reads the file name from this loader.
        foreach ($files as $file) {
            $own=[$root.'/'.$file=>true];
            $before=array_diff_key($registered->getValue($suite->tests),$own);
            $sums[$file]=hash_file('sha256',$root.'/'.$file);
            try { (new PHPUnit\Runner\TestSuiteLoader)->load($root.'/'.$file); }
            catch (PHPUnit\Runner\Exception) {} // A PHPUnit class.
            if (array_diff_key($registered->getValue($suite->tests),$own)!==$before) $elsewhere[$file]=true;
        }
    };
    ob_start();
    $load($files ? array_filter($files,static fn($file)=>is_file($root.'/'.$file)) : $all);
    // One that gives uses() to other files can change the answer for any of them.
    if ($elsewhere) $load(array_values(array_diff($all,array_keys($sums))));
    ob_end_clean();
    ksort($sums,SORT_STRING);

    $uses=$registered->getValue($suite->tests);
    // phpunit.xml leaves some groups out of the suite, such as load tests.
    $ignored=array_map(static fn($group)=>$group->textContent,
        iterator_to_array((new Dom\XPath(Dom\XMLDocument::createFromFile($root.'/phpunit.xml')))->query('/phpunit/groups/exclude/group'),false));
    $answers=$copies=$properties=$sources=[];
    foreach ($sums as $file=>$sum) {
        $answers[$file]=['sha256'=>$sum,'elsewhere'=>isset($elsewhere[$file])];
        if (!$case=$suite->tests->get($root.'/'.$file)) {
            $answers[$file]['phpunit']=true;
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
        sort($traits,SORT_STRING);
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
            'traits'=>$traits,'local'=>(object)$local,'excluded'=>$excluded];
    }
    return ['files'=>(object)$answers,'sources'=>(object)$sources];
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
