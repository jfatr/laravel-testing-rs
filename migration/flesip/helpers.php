<?php
declare(strict_types=1);

// Browser seeders and role methods share the project’s global fixture functions.
// Loading Pest.php itself would also register the entire project's hooks.
use PhpParser\Node\Stmt;
use PhpParser\ParserFactory;
use PhpParser\PrettyPrinter\Standard;

$parser=(new ParserFactory())->createForNewestSupportedVersion();
$nodes=$parser->parse(file_get_contents(getcwd().'/tests/Pest.php'));
$helpers=[];
foreach ($nodes as $node) {
    if ($node instanceof Stmt\Use_ || $node instanceof Stmt\GroupUse ||
        $node instanceof Stmt\Function_) {
        $helpers[]=$node;
    }
}
$path=dirname(getenv('FLESIP_TEST_PGDATA')).'/role-helpers.php';
if (file_put_contents($path.'.new',(new Standard())->prettyPrintFile($helpers))===false ||
    !rename($path.'.new',$path)) {
    throw new RuntimeException('Cannot write isolated role helpers');
}
