<?php
declare(strict_types=1);

// Pest services the synchronous export POST in the test process. A separate
// CLI process must not observe its intermediate row while that POST runs.
final class ExportRequest
{
    public function __construct(private readonly string $directory) {}

    private function locked(int $mode, Closure $work): mixed
    {
        $file=fopen($this->directory.'/bulk-export.lock','c+');
        if (!$file) throw new RuntimeException('Cannot open export fixture lock');
        try {
            $deadline=hrtime(true)+25_000_000_000;
            while (!flock($file,$mode|LOCK_NB,$busy)) {
                if (!$busy || hrtime(true)>=$deadline) throw new RuntimeException('Cannot synchronize export request');
                usleep(10000);
            }
            return $work();
        } finally {
            fclose($file);
        }
    }

    public function dispatch(string $method, string $path, Closure $handler): mixed
    {
        return $method==='POST' && trim($path,'/')==='api/v2/bulk-exports'
            ? $this->locked(LOCK_EX,$handler) : $handler();
    }

    public function beforeQuery(string $sql): void
    {
        if (preg_match('/\bfrom\s+"?bulk_exports\b/i',$sql)) {
            $this->locked(LOCK_SH,static fn () => null);
        }
    }
}
