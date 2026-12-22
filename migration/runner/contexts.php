<?php
declare(strict_types=1);

// Ask Pest which test case and traits each test file uses, and write the contexts map that
// the suite runner reads (cargo laravel-test suite contexts). From the application root:
//   APP_ENV=testing php contexts.php PREFIX MAP.php
// A file without a test case runs without Laravel: the map holds null for it.
use Pest\TestSuite;

[,$prefix,$target,$project]=$argv+[1=>null,null,null];
// The project's own trait, declared in its hook file, joins every context class.
$project=$project ? "    use \\$project;\n" : '';
if (!$target) exit("Usage: contexts.php PREFIX FILE [TRAIT]\n");
$root=getcwd();
require $root.'/vendor/autoload.php';
$suite=TestSuite::getInstance($root,'tests');
$kernel=Pest\Kernel::boot($suite,new Symfony\Component\Console\Input\ArrayInput([]),new Symfony\Component\Console\Output\NullOutput);
(new PHPUnit\TextUI\Configuration\Builder)->build(['phpunit','-c',$root.'/phpunit.xml']);

$files=[];
// Browser tests run in their own runner.
foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($root.'/tests',FilesystemIterator::SKIP_DOTS)) as $file)
    if (str_ends_with((string)$file,'Test.php') && !str_starts_with((string)$file,$root.'/tests/Browser/'))
        $files[]=substr((string)$file,strlen($root)+1);
sort($files,SORT_STRING);
ob_start();
// Loading a file declares its tests and does not run them. Pest reads the file name from this loader.
foreach ($files as $file) {
    try { (new PHPUnit\Runner\TestSuiteLoader)->load($root.'/'.$file); }
    catch (PHPUnit\Runner\Exception) {} // A PHPUnit class.
}
ob_end_clean();

$uses=(new ReflectionProperty($suite->tests,'uses'))->getValue($suite->tests);
// phpunit.xml leaves some groups out of the suite, such as load tests.
$ignored=array_map(static fn($group)=>$group->textContent,
    iterator_to_array((new Dom\XPath(Dom\XMLDocument::createFromFile($root.'/phpunit.xml')))->query('/phpunit/groups/exclude/group'),false));
$classes=$contexts=$excluded=$preambles=[];

function typeName(ReflectionType $type): string
{
    if ($type instanceof ReflectionNamedType)
        return ($type->allowsNull() && $type->getName()!=='mixed' && $type->getName()!=='null' ? '?' : '').
            ($type->isBuiltin() ? '' : '\\').$type->getName();
    $glue=$type instanceof ReflectionUnionType ? '|' : '&';
    return implode($glue,array_map(static fn($part)=>ltrim(typeName($part),'?'),$type->getTypes()));
}

// A trait declared inside a test file has no autoloader. Copy its imports, constants and the
// trait itself. The translated test brings its own functions.
function localDeclarations(string $trait, array &$preambles): void
{
    $file=(new ReflectionClass($trait))->getFileName();
    if (!str_ends_with($file,'Test.php') || isset($preambles[$file])) return;
    $parser=(new PhpParser\ParserFactory)->createForHostVersion();
    $printer=new PhpParser\PrettyPrinter\Standard;
    $out='';
    foreach ($parser->parse(file_get_contents($file)) as $node) {
        $namespace=$node instanceof PhpParser\Node\Stmt\Namespace_ ? ($node->name?->toString() ?? '') : '';
        $kept=array_filter($node instanceof PhpParser\Node\Stmt\Namespace_ ? $node->stmts : [$node],static fn($stmt)=>
            $stmt instanceof PhpParser\Node\Stmt\Use_ || $stmt instanceof PhpParser\Node\Stmt\GroupUse ||
            $stmt instanceof PhpParser\Node\Stmt\Const_ || $stmt instanceof PhpParser\Node\Stmt\Trait_);
        if ($kept) $out.="namespace $namespace {\n".$printer->prettyPrint(array_values($kept))."\n}\n";
    }
    $preambles[$file]=$out;
}
foreach ($files as $file) {
    if (!$case=$suite->tests->get($root.'/'.$file)) continue;
    foreach ($case->methods as $description=>$method) {
        $groups=$method->groups;
        foreach ($method->attributes as $attribute)
            if ($attribute->name===PHPUnit\Framework\Attributes\Group::class) array_push($groups,...$attribute->arguments);
        if (array_intersect($groups,$ignored)) $excluded[$file][]=$description;
    }
    $base=null;
    $traits=[];
    foreach ($uses as $path=>[$types]) {
        if ($path!==$root.'/'.$file && !(is_dir($path) && str_starts_with($root.'/'.$file,$path.'/'))) continue;
        foreach ($types as $type) {
            if (class_exists($type)) $base=$type;
            elseif (!preg_match("/(^|\\\\)Pest\\\\/",$type)) $traits[$type]=true; // Not the plugins.
        }
    }
    if (!$base) {
        $contexts[$file]=null;
        continue;
    }
    $traits=array_keys($traits);
    sort($traits,SORT_STRING);
    $name=$prefix.'_'.hash('sha256',implode("\n",[$base,...$traits]));
    // Rust reads test properties from outside the class, such as Laravel's $app and the $user a TenantTestCase keeps protected.
    $properties="    public \$app;\n";
    foreach ((new ReflectionClass($base))->getProperties(ReflectionProperty::IS_PROTECTED) as $property)
        if (!$property->isStatic() && !$property->isReadOnly() && $property->hasType() && !$property->hasDefaultValue() &&
            str_starts_with($property->getDeclaringClass()->getName(),'Tests\\'))
            $properties.="    public ".typeName($property->getType())." \$".$property->getName().";\n";
    foreach ($traits as $trait) localDeclarations($trait,$preambles);
    $classes[$name]="class $name extends \\$base {\n    use \\PestRustUnit\\FeatureLifecycle;\n$project".
        implode('',array_map(static fn($trait)=>"    use \\$trait;\n",$traits)).$properties."}\n";
    $contexts[$file]=$name;
}
ksort($classes,SORT_STRING);
ksort($preambles,SORT_STRING);
file_put_contents($target,"<?php\n".implode('',$preambles)."namespace {\n".implode("",$classes)."return ".var_export($contexts,true).";\n}\n");
file_put_contents(dirname($target).'/feature-excluded.json',json_encode((object)$excluded,JSON_PRETTY_PRINT|JSON_UNESCAPED_SLASHES|JSON_UNESCAPED_UNICODE)."\n");
