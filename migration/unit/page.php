<?php
declare(strict_types=1);

namespace PestRustUnit;

// A fresh browser per visit. The application bootstrap owns its server,
// seeded database, and Laravel test context. No browser plugin is loaded.
final class BrowserPage
{
    private static array $open=[];
    private mixed $process;
    private array $pipes=[];

    public static function helper(string $name): \Closure
    {
        $context=context();
        $method=new \ReflectionMethod($context,$name);
        if ($method->isStatic() || $method->isPrivate() || str_starts_with($name,'__'))
            throw new \LogicException('Expected an instance helper');
        return $method->getClosure($context);
    }

    private function __construct()
    {
        $pipes=[];
        $this->process=proc_open(['node',__DIR__.'/page.cjs'],[['pipe','r'],['pipe','w'],STDERR],$pipes);
        if (!is_resource($this->process)) throw new \RuntimeException('Cannot start Playwright');
        $this->pipes=$pipes;
        stream_set_timeout($this->pipes[1],90);
        self::$open[]=$this;
    }

    public static function visit(string $url): self
    {
        return (new self)->navigate($url);
    }

    public static function checked(self $page): self
    {
        return $page;
    }

    public function page(): self
    {
        return $this;
    }

    public function context(): self
    {
        return $this;
    }

    public function locator(string $selector): object
    {
        return new class($selector,$this->send(...)) {
            public function __construct(private string $selector,private \Closure $send) {}
            public function screenshot(array $options=[]): string
            {
                return ($this->send)('screenshot',[$this->selector,$options]);
            }
        };
    }

    private function send(string $method,array $args): mixed
    {
        $message=json_encode([$method,$args],JSON_THROW_ON_ERROR)."\n";
        while ($message!=='') {
            $written=fwrite($this->pipes[0],$message);
            if (!$written) throw new \RuntimeException('Cannot send browser command');
            $message=substr($message,$written);
        }
        $line=fgets($this->pipes[1]);
        if ($line===false) throw new \RuntimeException("Browser disconnected during $method");
        $reply=json_decode($line,true,512,JSON_THROW_ON_ERROR);
        if (isset($reply['error'])) throw new \RuntimeException($reply['error']);
        return $reply['value'] ?? null;
    }

    public function __call(string $method,array $args): mixed
    {
        $result=$this->send($method,$args);
        return in_array($method,['script','url'],true) ? $result : $this;
    }

    public static function closeAll(): void
    {
        foreach (self::$open as $page) {
            fclose($page->pipes[0]);
            fclose($page->pipes[1]);
            proc_close($page->process);
        }
        self::$open=[];
    }
}

// Existing application helpers can retain their page parameter type hints.
foreach (['PendingAwaitablePage','AwaitableWebpage','Webpage'] as $name) {
    $type='Pest\\Browser\\Api\\'.$name;
    if (class_exists($type,false)) throw new \LogicException('Browser plugin already loaded');
    class_alias(BrowserPage::class,$type);
}
register_shutdown_function(BrowserPage::closeAll(...));
