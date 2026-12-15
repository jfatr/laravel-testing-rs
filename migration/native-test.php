<?php
declare(strict_types=1);
require_once __DIR__.'/audit.php';

$input = <<<'TEST'
<?php
use App\Models\{User as Account, Team};
describe('outer', function (): void {
    describe('inner', function () {
        it('scalars', function (): void {
            expect(true)->toBeTrue()->and(false)->toBeFalse()->and(null)->toBeNull();
            expect(42)->toBe(42)->and('abc')->toBe('abc');
        });
    });
});
TEST;
[$report,$body] = translatePest($input);
if ($report['review'] || $report['cases'][0]['assertions'] !== 5 ||
    $report['cases'][0]['pest_name'] !== '`outer` → `inner` → it scalars') throw new RuntimeException('labels or count');

foreach ([
    'use function Custom\\expect;' . substr($input, strpos($input, 'describe')),
    'describe("a",function(){ beforeEach(fn()=>foo()); it("b",function(){expect(1)->toBe(1);}); });',
    'it("c",function(){expect(1)->toBe("1");});',
    'it("d",function(){expect(true)->toBeTrue()->and(foo())->toBeNull();});',
    'it("e",function(){expect(true)->toBeTrue()->unknown();});',
] as $source) {
    [$bad,$code] = translatePest('<?php '.$source);
    if (!$bad['review'] || $code !== '') throw new RuntimeException('accepted unsupported source');
}
$dir = sys_get_temp_dir().'/pest-native-'.bin2hex(random_bytes(6));
mkdir($dir,0700);
try {
    foreach ([0,1] as $negative) {
        $source = $negative ? str_replace('toBe(42)', 'toBe(41)', $input) : $input;
        [, $body] = translatePest($source);
        $body = str_replace("#[laravel_test]\nasync fn", "#[test]\nfn", $body);
        file_put_contents("$dir/native.rs",str_replace('app: TestApp','',$body));
        if (proc_close(proc_open(['rustc','--test',"$dir/native.rs",'-o',"$dir/test"], [],$pipes))) throw new RuntimeException('compile');
        $exit = proc_close(proc_open(["$dir/test"], [1=>['file',"$dir/log",'w']],$pipes));
        if ($exit !== ($negative ? 101 : 0)) throw new RuntimeException('Rust assertion result');
    }
} finally {
    foreach (glob("$dir/*") as $file) unlink($file);
    rmdir($dir);
}
echo "ok native scalar assertions and negative control\n";
