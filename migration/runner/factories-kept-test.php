<?php
declare(strict_types=1);

/**
 * What factories.php keeps from one run to the next never hides a change: after each one, a run with what the runs
 * before it kept writes the same as a run that has nothing.
 *
 * usage: php factories-kept-test.php AUTOLOAD, of a project with Laravel and nikic/php-parser
 */
$autoload = realpath($argv[1] ?? '') ?: exit("usage: php factories-kept-test.php AUTOLOAD\n");
$dir = sys_get_temp_dir().'/factories-kept-'.bin2hex(random_bytes(6));
$put = static function (string $file, string $code) use ($dir): void {
    if (!is_dir(dirname("$dir/$file"))) mkdir(dirname("$dir/$file"), 0700, true);
    file_put_contents("$dir/$file", $code);
};
/** What factories.php writes for the application, with what is kept beside $output. */
$run = static function (string $output) use ($dir): string {
    $process = proc_open([PHP_BINARY, '-d', 'memory_limit=512M', __DIR__.'/factories.php', $dir, "$dir/$output"], [1 => ['file', '/dev/null', 'w'], 2 => ['file', "$dir/errors", 'w']], $pipes);
    if (proc_close($process) !== 0) throw new RuntimeException('factories.php failed: '.file_get_contents("$dir/errors"));
    $bytes = (string) file_get_contents("$dir/$output");
    foreach (glob("$dir/seeders/*.php") as $file) $bytes .= "\0".basename($file)."\0".file_get_contents($file);
    return $bytes;
};
$same = static function (string $change, array $has, array $lacks = []) use ($dir, $run): void {
    $kept = $run('kept.rs');
    @unlink("$dir/fresh.rs.kept");
    if ($kept !== $run('fresh.rs')) throw new RuntimeException("$change: a run with what was kept writes something else");
    foreach ($has as $text) if (!str_contains($kept, $text)) throw new RuntimeException("$change: `$text` is missing");
    foreach ($lacks as $text) if (str_contains($kept, $text)) throw new RuntimeException("$change: `$text` is still there");
    echo "ok $change\n";
};

try {
    $put('vendor/autoload.php', '<?php $loader = require '.var_export($autoload, true).'; foreach (["App\\\\" => "app", "Tests\\\\" => "tests", "Database\\\\Factories\\\\" => "database/factories", "Database\\\\Seeders\\\\" => "database/seeders", "Package\\\\" => "vendor/package"] as $name => $folder) $loader->addPsr4($name, dirname(__DIR__)."/$folder"); return $loader;');
    $put('bootstrap/app.php', '<?php return Illuminate\Foundation\Application::configure(basePath: dirname(__DIR__))->withExceptions()->withMiddleware()->create();');
    mkdir("$dir/bootstrap/cache");
    $put('config/hashing.php', '<?php return ["driver" => "bcrypt", "bcrypt" => ["rounds" => 4]];');
    $put('config/auth.php', '<?php return ["guards" => ["web" => ["driver" => "session", "provider" => "users"]], "providers" => ["users" => ["driver" => "eloquent", "model" => "FirstUser"]]];');
    $put('config/database.php', '<?php return ["default" => "sqlite", "connections" => ["sqlite" => ["driver" => "sqlite", "database" => ":memory:", "prefix" => ""]]];');
    $put('app/Limits.php', '<?php namespace App; class Limits { const MOST = "most one"; }');
    $put('app/Status.php', '<?php namespace App; enum Status: string { const FIRST = "first one"; case Paid = "paid"; }');
    $put('app/Models/Base.php', '<?php namespace App\Models; abstract class Base extends \Illuminate\Database\Eloquent\Model { const KIND = "kind one"; public static function within($query) { $query->where("tag", "scope one"); } public function inherited() { return "inherited one"; } }');
    $put('app/Models/Named.php', '<?php namespace App\Models; trait Named { public function named() { return "named one"; } }');
    $put('app/Models/Order.php', '<?php namespace App\Models; class Order extends Base { use Named, \Illuminate\Database\Eloquent\Factories\HasFactory;
        public function scopeReady($query) { self::within($query); } public function kind() { return self::KIND; } public function most() { return \App\Limits::MOST; } public function status() { return \App\Status::FIRST; }
        public function getTitleAttribute() { return \App\Limits::MOST." title"; } public function own() { return "own one"; } }');
    $put('database/factories/OrderFactory.php', '<?php namespace Database\Factories; class OrderFactory extends \Illuminate\Database\Eloquent\Factories\Factory { protected $model = \App\Models\Order::class;
        public function definition(): array { return ["most" => \App\Limits::MOST, "password" => bcrypt("password")]; } }');
    $put('app/Service.php', '<?php namespace App; class Service {
        public string $category = "category one";
        public function __construct(string $label = "label one") {}
        public static function lookup(string $key = "key one") {}
        public function find(string $term = "term one") { return $term; } }');
    $put('tests/Feature/OrderTest.php', '<?php use App\Limits; use App\Service; const LOCAL = "local one"; it("reads", function () { expect(Limits::MOST)->toBe(LOCAL); (new Service(label: "a"))->find(term: "x"); Service::lookup(key: "b"); app(Service::class)->category; });');

    $put('vendor/package/Operation.php', '<?php namespace Package; class Operation { const LABEL = "package one"; public function down() { return "down one"; } }');
    $put('database/operations/update.php', '<?php return new class extends \\Package\\Operation {
        public function up() { return parent::LABEL; } };');
    $put('database/seeders/DatabaseSeeder.php', '<?php namespace Database\Seeders;
        class DatabaseSeeder extends \Illuminate\Database\Seeder {
            public function run() { $this->call(Orders::class); return [\App\Limits::MOST, \App\Status::FIRST, \App\Models\Order::KIND]; }
        }');
    $put('database/seeders/Orders.php', '<?php namespace Database\Seeders;
        class Orders extends \Illuminate\Database\Seeder { use \App\SeedRows; }');
    $put('app/SeedRows.php', '<?php namespace App; trait SeedRows { public function run() { return "rows one"; } }');
    $put('tests/Feature/DataTest.php', '<?php require database_path("operations/update.php");');

    $put('app/LocalTrait.php', '<?php namespace App; trait LocalTrait { public function text() { return "trait one"; } }');
    $put('tests/Feature/LocalTest.php', '<?php
        class LocalData { use \App\LocalTrait; public function limit() { return \App\Limits::MOST; } }');
    $put('tests/Helpers.php', '<?php function localValue() { return ["helper one", \App\Limits::MOST]; }');
    $put('app/Jobs/Publish.php', '<?php
namespace App\Jobs;
class Publish implements \Illuminate\Contracts\Queue\ShouldQueue {
    use \Illuminate\Bus\Batchable;
    public function handle() {}
}');
    $put('app/Dispatch.php', '<?php
namespace App;
use Illuminate\Support\Facades\Bus;
class Dispatch { public function run() { Bus::batch([new \App\Jobs\Publish]); } }');
    $batch = '("App\\\\Jobs\\\\Publish", true)';

    $same('the first run', ['kind one', 'most one', 'first one', 'inherited one', 'named one', 'own one', 'local one', 'term one', 'FirstUser']);
    $same('nothing changed', ['kind one', 'local one', 'rows one', 'package one', 'down one', 'trait one', 'helper one', 'scope one', 'scope:ready', 'label one', 'key one', 'category one', $batch]);
    $edit = static function (string $file, string $from, string $to) use ($dir): void {
        $code = (string) file_get_contents("$dir/$file");
        if (!str_contains($code, $from)) throw new RuntimeException("$file has no `$from`");
        file_put_contents("$dir/$file", str_replace($from, $to, $code));
    };
    foreach ([
        'a trait of a class local to a test' => ['app/LocalTrait.php', 'trait one', 'trait two'],
        'a function shared by tests' => ['tests/Helpers.php', 'helper one', 'helper two'],
        'a helper of a scope inherited from a parent' => ['app/Models/Base.php', 'scope one', 'scope two'],
        'a seeder trait reached from another seeder' => ['app/SeedRows.php', 'rows one', 'rows two'],
        'an operation parent in a package' => ['vendor/package/Operation.php', 'down one', 'down two'],
        'an inherited package constant' => ['vendor/package/Operation.php', 'package one', 'package two'],
        'a method of the model' => ['app/Models/Order.php', 'own one', 'own two'],
        'a constant of the parent class' => ['app/Models/Base.php', 'kind one', 'kind two'],
        'a method of the parent class' => ['app/Models/Base.php', 'inherited one', 'inherited two'],
        'a method of a trait' => ['app/Models/Named.php', 'named one', 'named two'],
        'a constant of another class' => ['app/Limits.php', 'most one', 'most two'],
        'a constant of an enum' => ['app/Status.php', 'first one', 'first two'],
        'the configuration' => ['config/auth.php', 'FirstUser', 'SecondUser'],
        'a constant of a test file' => ['tests/Feature/OrderTest.php', 'local one', 'local two'],
        'the signature of what a test calls' => ['app/Service.php', 'term one', 'term two'],
    ] as $change => [$file, $from, $to]) {
        $edit($file, $from, $to);
        $same($change, [$to], [$from]);
    }
    $put('routes/other.php', '<?php \App\Jobs\Publish::dispatch();');
    $same('the same job outside the batch', [], [$batch]);
    unlink("$dir/routes/other.php");
    $same('only dispatched in a batch again', [$batch]);
    $edit('app/Jobs/Publish.php', 'use \Illuminate\Bus\Batchable;', '');
    $same('the job lost its trait', [], [$batch]);

    $edit('config/hashing.php', '"rounds" => 4', '"rounds" => 5');
    $same('the bcrypt cost', ['$2y$05$'], ['$2y$04$']);
    $edit('config/hashing.php', '"rounds" => 5', '"rounds" => 12');
    $salt = substr(strtr(base64_encode(hash('sha256', 'password', true)), '+', '.'), 0, 22);
    $same('the default Laravel example', [crypt('password', '$2y$12$'.$salt)], ['$2y$05$']);
    $edit('config/hashing.php', '"rounds" => 12', '"rounds" => 4');
    $edit('app/Status.php', 'const FIRST = "first two"; case Paid', 'case FIRST = "case one"; case Paid');
    $same('a constant that is now a case', ['\\\\App\\\\Status::FIRST'], ['first two']);
    $edit('app/Limits.php', '"most two"', '\App\Models\Base::KIND." of the limits"');
    $same('a constant that reads another', ['kind two of the limits'], ['most two']);
    $edit('app/Models/Base.php', 'kind two', 'kind three');
    $same('the constant that it reads', ['kind three of the limits'], ['kind two']);
    $edit('app/Models/Order.php', 'use Named, ', 'use ');
    $same('a trait that the model has no more', [], ['named two']);
    $put('tests/Feature/OtherTest.php', '<?php const OTHER = "other one"; it("reads", fn () => expect(OTHER)->toBe(PHP_INT_SIZE));');
    $same('a new test file', ['other one', 'PHP_INT_SIZE']);
    unlink("$dir/tests/Feature/OtherTest.php");
    $same('a test file that is gone', [], ['other one', 'PHP_INT_SIZE']);
    $edit('tests/Feature/OrderTest.php', 'it("reads"', 'it("reads');
    $same('a test file that PHP cannot read', [], ['local two']);

    rename("$dir/database/operations/update.php", "$dir/database/operations/renamed.php");
    $edit('tests/Feature/DataTest.php', 'operations/update.php', 'operations/renamed.php');
    $same('renamed operation', ['Operations._renamed.php', 'package two'], ['Operations._update.php']);
    unlink("$dir/database/operations/renamed.php");
    $same('deleted operation', ['rows two'], ['Operations._renamed.php', 'down two']);
    unlink("$dir/kept.rs.kept");
    mkdir("$dir/kept.rs.kept");
    $same('cache cannot be published', ['rows two']);
    rmdir("$dir/kept.rs.kept");
    $same('missing cache', ['rows two']);

    // What is kept is really what the next run reads, and only of the same command and PHP, and whole.
    [$version, , $kept] = explode("\n", (string) file_get_contents("$dir/kept.rs.kept"), 3);
    $other = str_replace('own two', 'own xxx', $kept);
    $write = static fn (string $version, string $sum) => file_put_contents("$dir/kept.rs.kept", "$version\n$sum\n$other");
    $write($version, hash('sha256', $other));
    if (!str_contains($run('kept.rs'), 'own xxx')) throw new RuntimeException('a run reads everything again');
    echo "ok what is kept is read\n";
    $write(hash('sha256', 'another'), hash('sha256', $other));
    $same('another version of the command or of PHP', ['own two'], ['own xxx']);
    $write($version, hash('sha256', $kept));
    $same('a file that was not written whole', ['own two'], ['own xxx']);
    file_put_contents("$dir/kept.rs.kept", 'x');
    $same('a file that is something else', ['own two']);
} finally {
    foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($dir, FilesystemIterator::SKIP_DOTS), RecursiveIteratorIterator::CHILD_FIRST) as $file) $file->isDir() ? rmdir($file->getPathname()) : unlink($file->getPathname());
    rmdir($dir);
}
