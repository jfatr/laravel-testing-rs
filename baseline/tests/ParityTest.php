<?php
declare(strict_types=1);

beforeEach(function () {
    $this->log = tempnam(sys_get_temp_dir(), 'effects');
    $this->proc = proc_open([PHP_BINARY, '-S', '127.0.0.1:0', 'router.php'],
        [2 => ['pipe','w']], $pipes, __DIR__.'/../../php',
        ['APP_ENV'=>'testing','LARAVEL_TEST_EFFECTS'=>$this->log] + getenv());
    $this->stderr = $pipes[2];
    stream_set_timeout($this->stderr, 10);
    $line = fgets($this->stderr);
    if (!preg_match('~(http://127[.]0[.]0[.]1:[0-9]+)~', $line, $match)) {
        throw new RuntimeException("PHP startup failed: ".$line);
    }
    $this->base = $match[1];
});
afterEach(function () {
    proc_terminate($this->proc);
    fclose($this->stderr);
    proc_close($this->proc);
    unlink($this->log);
});
it('press button',function(){
    $page = visit($this->base.'/');
    expect($page->text('#result'))->toBe('');
    $page->press('Submit');
    expect($page->text('#result'))->toBe('Button Pressed');
})->repeat((int) (getenv('BENCH_COPIES') ?: 1));
it('click link',function(){
    $page = visit($this->base.'/');
    $page->assertUrlIs($this->base);
    $page->click('About Us');
    $page->assertPathIs('/about')->assertUrlIs($this->base.'/about')->assertSee('About Page');
})->repeat((int) (getenv('BENCH_COPIES') ?: 1));
it('issue receipt',function(){
    $check = function(int $expected) {
        $rows = array_map(fn($line) => json_decode($line,true,flags: JSON_THROW_ON_ERROR),file($this->log));
        expect($rows)->not->toBeEmpty();
        foreach (['sent'=>'Receipt','queued'=>'Receipt','pushed'=>'GeneratePdf'] as $kind=>$type) {
            expect(array_sum(array_map(fn($row)=>$row[$kind][$type]??0,$rows)))->toBe($expected);
        }
    };
    $page = visit($this->base.'/');
    $page->assertSee('Issue');
    $check(0);
    $page->press('Issue')->assertSee('Issued');
    $check(1);
})->repeat((int) (getenv('BENCH_COPIES') ?: 1));
