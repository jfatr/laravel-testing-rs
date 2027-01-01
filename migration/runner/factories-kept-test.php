<?php
declare(strict_types=1);

/**
 * What factories.php keeps from one run to the next never hides a change: after each one, a run with what the runs
 * before it kept writes the same as a run that has nothing.
 *
 * usage: php factories-kept-test.php AUTOLOAD, of a project with Laravel and nikic/php-parser
 */
$autoload = realpath($argv[1] ?? '');
if (!$autoload) {
    fwrite(STDERR, "usage: php factories-kept-test.php AUTOLOAD\n");
    exit(2);
}
$dir = sys_get_temp_dir().'/factories-kept-'.bin2hex(random_bytes(6));
$put = static function (string $file, string $code) use ($dir): void {
    if (!is_dir(dirname("$dir/$file"))) mkdir(dirname("$dir/$file"), 0700, true);
    file_put_contents("$dir/$file", $code);
};
/** What factories.php writes for the application, with what is kept beside $output. */
$run = static function (string $output) use ($dir): string {
    $process = proc_open([PHP_BINARY, '-d', 'memory_limit=512M', __DIR__.'/factories.php', $dir, "$dir/$output"], [1 => ['file', '/dev/null', 'w'], 2 => ['file', "$dir/errors", 'w']], $pipes);
    if (proc_close($process) !== 0) throw new RuntimeException('factories.php failed: '.file_get_contents("$dir/errors"));
    return (string) file_get_contents("$dir/$output");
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
    $put('vendor/autoload.php', '<?php $loader = require '.var_export($autoload, true).'; foreach (["App\\\\" => "app", "Tests\\\\" => "tests", "Database\\\\Factories\\\\" => "database/factories"] as $name => $folder) $loader->addPsr4($name, dirname(__DIR__)."/$folder"); return $loader;');
    $put('bootstrap/app.php', '<?php return Illuminate\Foundation\Application::configure(basePath: dirname(__DIR__))->withExceptions()->withMiddleware()->create();');
    mkdir("$dir/bootstrap/cache");
    $put('config/auth.php', '<?php return ["guards" => ["web" => ["driver" => "session", "provider" => "users"]], "providers" => ["users" => ["driver" => "eloquent", "model" => "FirstUser"]]];');
    $put('config/database.php', '<?php return ["default" => "sqlite", "connections" => ["sqlite" => ["driver" => "sqlite", "database" => ":memory:", "prefix" => ""]]];');
    $put('app/Limits.php', '<?php namespace App; class Limits { const MOST = "most one"; }');
    $put('app/Status.php', '<?php namespace App; enum Status: string { const FIRST = "first one"; case Paid = "paid"; }');
    $put('app/Models/Base.php', '<?php namespace App\Models; abstract class Base extends \Illuminate\Database\Eloquent\Model { const KIND = "kind one"; public function inherited() { return "inherited one"; } }');
    $put('app/Models/Named.php', '<?php namespace App\Models; trait Named { public function named() { return "named one"; } }');
    $put('app/Models/Order.php', '<?php namespace App\Models; class Order extends Base { use Named, \Illuminate\Database\Eloquent\Factories\HasFactory;
        public function kind() { return self::KIND; } public function most() { return \App\Limits::MOST; } public function status() { return \App\Status::FIRST; }
        public function getTitleAttribute() { return \App\Limits::MOST." title"; } public function own() { return "own one"; } }');
    $put('database/factories/OrderFactory.php', '<?php namespace Database\Factories; class OrderFactory extends \Illuminate\Database\Eloquent\Factories\Factory { protected $model = \App\Models\Order::class;
        public function definition(): array { return ["most" => \App\Limits::MOST]; } }');
    $put('app/Service.php', '<?php namespace App; class Service { public function find(string $term = "term one") { return $term; } }');
    $put('tests/Feature/OrderTest.php', '<?php use App\Limits; use App\Service; const LOCAL = "local one"; it("reads", function () { expect(Limits::MOST)->toBe(LOCAL); (new Service)->find(term: "x"); });');

    $same('the first run', ['kind one', 'most one', 'first one', 'inherited one', 'named one', 'own one', 'local one', 'term one', 'FirstUser']);
    $same('nothing changed', ['kind one', 'local one']);
    $edit = static function (string $file, string $from, string $to) use ($dir): void {
        $code = (string) file_get_contents("$dir/$file");
        if (!str_contains($code, $from)) throw new RuntimeException("$file has no `$from`");
        file_put_contents("$dir/$file", str_replace($from, $to, $code));
    };
    foreach ([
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
    $edit('app/Status.php', 'const FIRST = "first two"; case Paid', 'case FIRST = "case one"; case Paid');
    $same('a constant that is now a case', ['\\\\App\\\\Status::FIRST'], ['first two']);
    $edit('app/Limits.php', '"most two"', '\App\Models\Base::KIND." of the limits"');
    $same('a constant that reads another', ['kind two of the limits'], ['most two']);
    $edit('app/Models/Base.php', 'kind two', 'kind three');
    $same('the constant that it reads', ['kind three of the limits'], ['kind two']);
    $edit('app/Models/Order.php', 'public function own()', '
        public function save(array $options = []) { $this->title = "saved one"; return parent::save($options); }
        public function purge() { return $this->hasMany(self::class)->where("most", "purged one")->delete(); }
        public function news() { return $this->hasMany(self::class)->where("most", "news one")->latest(); }
        public function own()');
    $same('a method that does something of a relation, and one that is a relation', ['parent_save', 'saved one', 'purged one'], ['news one']);
    $edit('app/Models/Base.php', 'public function inherited()', 'public function save(array $options = []) { return parent::save($options); } public function inherited()');
    $same('a parent class that now has the method', ['("App\\\\Models\\\\Order", "save", "")'], ['parent_save']);
    // It writes the seeders beside what it was asked for, where an application may have its own.
    $put('database/seeders/DatabaseSeeder.php', '<?php namespace Database\Seeders; class DatabaseSeeder extends \Illuminate\Database\Seeder { public function run(): void {} }');
    $run('database/factories.rs');
    if (!is_file("$dir/database/seeders/DatabaseSeeder.php")) throw new RuntimeException('a run took away the seeders of the application');
    echo "ok the seeders of the application\n";
    $edit('app/Models/Order.php', 'use Named, ', 'use ');
    $same('a trait that the model has no more', [], ['named two']);
    $put('tests/Feature/OtherTest.php', '<?php const OTHER = "other one"; it("reads", fn () => expect(OTHER)->toBe(PHP_INT_SIZE));');
    $same('a new test file', ['other one', 'PHP_INT_SIZE']);
    unlink("$dir/tests/Feature/OtherTest.php");
    $same('a test file that is gone', [], ['other one', 'PHP_INT_SIZE']);
    $edit('tests/Feature/OrderTest.php', 'it("reads"', 'it("reads');
    $same('a test file that PHP cannot read', [], ['local two']);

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
