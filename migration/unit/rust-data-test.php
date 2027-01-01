<?php
declare(strict_types=1);

// The code that gives the rows of a step to Rust: that of a browser test, and that of a class of the tests.
require_once dirname(__DIR__).'/runner/rust-data.php';
use PestRustUnit\RustData;

$same = static function (string $given, string $expected, string $label): void {
    if ($given!==$expected) throw new RuntimeException("$label\n  given:    $given\n  expected: $expected");
};
$m = "\1";
$t = "\2";
$cases = [
    ['\A\X::factory()->create($args[0])',"\\PestRustUnit\\rowsMade('\\\\A\\\\X::factory()->create($m)',[\$args[0]],true,static fn()=>\\A\\X::factory()->create(\$args[0]))"],
    ['(context()->x = ($args[1]->create($args[2])))',"(context()->x = (\\PestRustUnit\\rowsMade('{$m}->create($m)',[\$args[1],\$args[2]],true,static fn()=>\$args[1]->create(\$args[2]))))"],
    ['\A\X::factory()->open()',"\\PestRustUnit\\rowsLater('\\\\A\\\\X::factory()->open()',[],\\A\\X::factory()->open())"],
    // Another value each time, or one that the test can change: the factory that PHP has goes on.
    ['\A\X::factory()->state([\'a\'=>\Str::uuid()])','\A\X::factory()->state([\'a\'=>\Str::uuid()])'],
    ['\A\X::factory()->for(context()->y)','\A\X::factory()->for(context()->y)'],
    ['(\A\X::factory()->for($args[0]))->create()',"\\PestRustUnit\\rowsMade('\\\\A\\\\X::factory()->for($m)->create()',[\$args[0]],true,static fn()=>\\A\\X::factory()->for(\$args[0])->create())"],
    ['(\A\X::query()->where($args[0], context()->y->id))->count()',"\\PestRustUnit\\rowsOf(20,['\\\\A\\\\X::query()->where($m, {$t}->y->id)->count()',true,\$args[0]],static fn()=>\\A\\X::query()->where(\$args[0], context()->y->id)->count())"],
    ['databaseHas($args[0],$args[1],$args[2])','testingStep(2,$args)'],
    ['\Illuminate\Support\Facades\Event::fake()','\PestRustUnit\rowsHeard(static fn()=>\Illuminate\Support\Facades\Event::fake())'],
    ['\f(\A\X::factory()->raw()->id, 1)','\f(\A\X::factory()->raw()->id, 1)'],
    ['$args[0]->name','$args[0]->name'],
];
foreach ($cases as [$given,$expected]) $same(RustData::binding($given,true),$expected,$given);

$class = <<<'PHP'
<?php
namespace Tests;

use App\Models\{User};
use App\Models\Team as Group;

abstract class TestCase
{
    private function member(array $given = [])
    {
        $other = Local::factory()->create();
        $user = Group::factory()->create([
            'owner_id' => $this->owner->id,
            'made_at' => time(),
        ] + $given);
        $kept = Group::factory()->create(['key' => $this->key()]);
        $lazy = Group::factory()->state(fn () => ['a' => 1])->create();
        return static::factory()->create();
    }
}
PHP;
$same(RustData::declared($class),$class,'A group of names leaves the file as it is');
$class = str_replace('use App\Models\{User};','use App\Models\User;',$class);
$made = RustData::declared($class);
if (substr_count($made,"\n")!==substr_count($class,"\n")) throw new RuntimeException('The lines of a class changed');
if (substr_count($made,'RustData::made(')!==2) throw new RuntimeException("Expected two steps in a class:\n$made");
foreach (["'\\\\Tests\\\\Local::factory()->create()',[],false","'\\\\App\\\\Models\\\\Team::factory()->create([ \\'owner_id\\' => {$m}->id, \\'made_at\\' => \\\\time(), ] + $m)',[\$this->owner,\$given],false"] as $step)
    if (!str_contains($made,$step) && !str_contains($made,str_replace('\\\\time()','time()',$step))) throw new RuntimeException("Expected $step in:\n$made");
// A function that can change a variable gets it in PHP, where the lines after it read it.
foreach (['array_shift($given)','array_shift($given[\'x\'])','\Arr::pull($given, \'x\')','$next($given)'] as $changes)
    $same(RustData::declared($one = "<?php class A { function b(\$given) { \\C::factory()->create(['d' => $changes]); } }"),$one,$changes);
foreach (['strtolower($given)','\next_name([$given])'] as $reads)
    if (!str_contains(RustData::declared("<?php class A { function b(\$given) { \\C::factory()->create(['d' => $reads]); } }"),'RustData::made(')) throw new RuntimeException("Expected a step with $reads");
echo 'Verified ',count($cases)," steps of the data in Rust\n";

// A fork asks on a socket of its own: on the one of its parent, each could read the answer of the other.
if (function_exists('pcntl_fork') && function_exists('socket_create')) {
    $path = sys_get_temp_dir().'/rust-data-'.getmypid().'.sock';
    $server = socket_create(AF_UNIX,SOCK_STREAM,0);
    socket_bind($server,$path);
    socket_listen($server);
    socket_set_nonblock($server);
    $connect = new ReflectionMethod(RustData::class,'connectSqlite');
    $accepted = static function () use ($server): int { for ($n = 0; @socket_accept($server); ++$n); return $n; };
    try {
        $connect->invoke(null,$path);
        $connect->invoke(null,$path);
        if (($n=$accepted())!==1) throw new RuntimeException("Expected one connection of a process, got $n");
        $child = pcntl_fork();
        if ($child===0) {
            $connect->invoke(null,$path);
            posix_kill(getmypid(),SIGKILL); // Nothing of the parent runs at the end of its copy.
        }
        pcntl_waitpid($child,$status);
        if (($n=$accepted())!==1) throw new RuntimeException("Expected a connection of the fork, got $n");
    } finally {
        socket_close($server);
        unlink($path);
    }
}
echo "Verified the socket of each process\n";
