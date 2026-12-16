#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cat > "$dest/boot.php" <<'PHP'
<?php
namespace Illuminate\Database {
    interface ConnectionInterface {}
}
namespace App {
    final class Holder implements \Illuminate\Database\ConnectionInterface {
        public bool $committed=false;
        public function statement(string $sql): void {}
        public function table(string $table): self { return $this; }
        public function where(string $key,string $value): self { return $this; }
        public function exists(): bool { return true; }
        public function commit(): void { $this->committed=true; }
    }
}
PHP
cat > "$dest/RaceTest.php" <<'PHP'
<?php
const SAMPLE_POLLS=2;
const SAMPLE_DELAY=100;
function waitForRival(App\Holder $holder,Closure $task): array {
    $out=tempnam(sys_get_temp_dir(),'sample_');
    $rivalApplicationName='local';
    $rivalPid=pcntl_fork();
    if ($rivalPid===0) {
        file_put_contents($out,(string)$task());
        posix_kill(getmypid(),SIGKILL);
    }
    $rivalWaited=false;
    foreach (range(1,SAMPLE_POLLS) as $poll) {
        $holder->statement('SELECT pg_stat_clear_snapshot()');
        $rivalWaited=$holder->table('pg_stat_activity')->where('application_name',$rivalApplicationName)
            ->where('wait_event_type','Lock')->exists();
        if ($rivalWaited) {break;}
        usleep(SAMPLE_DELAY);
    }
    $holder->commit();
    pcntl_waitpid($rivalPid,$rivalExitStatus);
    $answer=(int)file_get_contents($out);
    unlink($out);
    return [$rivalWaited,$answer];
}
describe('race',function(){
    test('separate process',function(){
        $holder=new App\Holder();
        [$waited,$pid]=waitForRival($holder,fn():int=>getmypid());
        expect($pid)->toBeGreaterThan(0)->not->toBe(getmypid());
        expect($waited)->toBeTrue();
        expect($holder->committed)->toBeTrue();
    })->skip(fn():bool=>!function_exists('pcntl_fork'),'requires fork');
})->skip(fn():bool=>!function_exists('posix_kill'),'requires posix');
PHP
php migration/unit.php "$dest/RaceTest.php" "$dest/out" --preserve-inactive || { cat "$dest/out/report.json"; exit 1; }
grep -q 'lockRace(' "$dest/out/"*.php
rustc --edition 2021 --test -Dwarnings "$dest/out/tests.rs" -o "$dest/out/run"
UNIT_BOOTSTRAP="$dest/boot.php" "$dest/out/run"
