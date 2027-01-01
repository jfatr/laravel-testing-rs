<?php
declare(strict_types=1);

namespace PestRustUnit;

// The page that a test gets from visit(), with the methods of Pest Browser's Webpage. The rules for
// finding an element, waiting and checking are in page.cjs. The application bootstrap owns its server,
// seeded database, and Laravel test context. No browser plugin is loaded.
final class BrowserPage
{
    private static array $open=[];
    private static int $owner=0;
    private static int $checked=0;
    private static int $asserted=0; // the checks of all the pages, which PHPUnit does not count here
    public static array $settings=[]; // pest()->browser() of the test's Pest.php
    // The names of the arguments of each method that a test can call by name or leave out.
    private const array PARAMETERS=[
        'click'=>['text','options'],'press'=>['button','options'],'typeSlowly'=>['field','value','delay'],'pressAndWaitFor'=>['button','seconds'],
        'check'=>['field','value'],'uncheck'=>['field','value'],'radio'=>['field','value'],'type'=>['field','value'],'fill'=>['field','value'],
        'append'=>['field','value'],'select'=>['field','option'],'attach'=>['field','path'],'drag'=>['from','to'],'keys'=>['selector','keys'],
        'resize'=>['width','height'],'wait'=>['seconds'],'navigate'=>['url','options'],'screenshot'=>['fullPage','filename'],
        'screenshotElement'=>['selector','filename'],'assertScript'=>['expression','expected'],'assertRoute'=>['route','parameters'],
        'assertQueryStringHas'=>['name','value'],'assertNoAccessibilityIssues'=>['level'],'assertSeeIn'=>['selector','text'],
        'assertDontSeeIn'=>['selector','text'],'assertCount'=>['selector','expected'],'assertValue'=>['field','value'],
        'assertChecked'=>['field','value'],'assertNotChecked'=>['field','value'],'assertAttribute'=>['selector','attribute','value'],
        'script'=>['content'],'waitForEvent'=>['state'],
    ];
    // Any other method gives the page back.
    private const array READS=['script','evaluate','url','content','value','text','attribute','title'];
    // width, height, pixels per CSS pixel, phone or tablet, touch screen
    private const array DEVICES=[
        'desktop'=>[1728,1117,2,false,false],'mobile'=>[375,812,2,true,true],'macbook16'=>[1536,960,2,false,false],
        'macbook14'=>[1512,982,2,false,false],'macbookAir'=>[1440,900,2,false,false],'iPhone15Pro'=>[393,852,3,true,true],
        'iPhone15'=>[390,844,3,true,true],'iPhone14Pro'=>[393,852,3,true,true],'iPhoneSE'=>[320,568,2,true,true],
        'iPadPro'=>[1024,1366,2,true,true],'iPadMini'=>[768,1024,2,true,true],'pixel8'=>[412,915,2.625,true,true],
        'pixel7'=>[412,915,2.625,true,true],'pixel6a'=>[360,800,2.5,true,true],'galaxyS24Ultra'=>[412,915,3,true,true],
        'galaxyS23'=>[412,915,3,true,true],'galaxyS22'=>[360,800,3,true,true],'galaxyNote20'=>[412,915,2.75,true,true],
        'galaxyTabS8'=>[1600,2560,2.5,true,true],'surfacePro9'=>[1440,960,2,false,true],'surfaceLaptop5'=>[2256,1504,1.5,false,false],
        'oneplus11'=>[412,915,2.75,true,true],'xiaomi13'=>[393,873,3,true,true],'huaweiP50'=>[360,780,2.75,true,true],
    ];
    private mixed $process=null; // Node, or null when it is the page host
    private array $pipes=[]; // to the browser and from it

    public static function helper(string $name): \Closure
    {
        $context=context();
        $method=new \ReflectionMethod($context,$name);
        if ($method->isStatic() || $method->isPrivate() || str_starts_with($name,'__'))
            throw new \LogicException('Expected an instance helper');
        self::$checked=contextAssertions()+self::$asserted;
        return $method->getClosure($context);
    }

    // The checks that the last helper of the test case made in PHP.
    public static function checks(): int
    {
        return contextAssertions()+self::$asserted-self::$checked;
    }

    // $context: the options of the browser context. The browser starts and navigates at the first use
    // of the page, as in Pest: what the test does before it is there when the page loads.
    private function __construct(private string $url,private array $context,private ?self $parent=null,private int $frame=0,private ?string $host=null) {}

    public static function visit(string $url,array $options=[]): self
    {
        return new self($url,$options);
    }

    // Wait as a person would, while the application answers the page.
    public static function pause(int|float $seconds): void
    {
        if (!Registry::$server) {
            usleep((int)($seconds*1e6));
            return;
        }
        // Nobody writes to this one.
        $idle=stream_socket_pair(STREAM_PF_UNIX,STREAM_SOCK_STREAM,0);
        Registry::$server->serveUntil($idle[0],(float)$seconds);
    }

    // What a check with the name of a page's check is of. A response and a component have their own.
    public static function checked(object $page): object
    {
        if ($page instanceof self || $page instanceof \Illuminate\Testing\TestResponse || $page instanceof \Livewire\Features\SupportTesting\Testable) return $page;
        throw new \LogicException('Expected a page, and not '.$page::class);
    }

    private function start(): void
    {
        $host=getenv('UNIT_PAGE_HOST');
        if ($host && $socket=self::connect($host)) {
            $this->pipes=[$socket,$socket];
            $names=['UNIT_BROWSER_URL','UNIT_LARAVEL_ROOT','PEST_SCREENSHOTS_DIR','PEST_BROWSER_AXE_PATH'];
            $place=['cwd'=>getcwd(),'env'=>(object)array_filter(array_combine($names,array_map(getenv(...),$names)),is_string(...))];
            fwrite($socket,json_encode($place,JSON_THROW_ON_ERROR)."\n");
        } else {
            $pipes=[];
            $this->process=proc_open(['node',__DIR__.'/page.cjs'],[['pipe','r'],['pipe','w'],STDERR],$pipes);
            if (!is_resource($this->process)) throw new \RuntimeException('Cannot start Playwright');
            $this->pipes=$pipes;
        }
        stream_set_timeout($this->pipes[1],180);
        if (self::$owner!==getmypid()) self::$open=[];
        self::$owner=getmypid();
        self::$open[]=$this;
        $address=self::address($this->url);
        if ($this->host!==null) $address='http://'.$this->host.':'.parse_url((string)getenv('UNIT_BROWSER_URL'),PHP_URL_PORT).applicationPath($address,getenv('UNIT_BROWSER_URL') ?: null);
        $this->exchange('open',[$address,(object)$this->context,(object)self::$settings]);
    }

    // A path of the application, or a whole URL of a host that the project declares.
    private static function address(string $url): string
    {
        $hosts=json_decode(getenv('UNIT_PAGE_HOSTS') ?: '[]',true);
        $hasHosts=$hosts && Registry::$server;
        if ($hasHosts) require_once __DIR__.'/project.php';
        return $hasHosts ? Project::address($url,$hosts) : applicationAddress($url,getenv('UNIT_BROWSER_URL') ?: null);
    }

    // The first page of a test process can come before its host listens. A host that stopped has no directory:
    // the page has its own process then.
    private static function connect(string $host): mixed
    {
        for ($end=microtime(true)+30;microtime(true)<$end && is_dir(dirname($host));usleep(2000)) {
            if ($socket=@stream_socket_client("unix://$host")) return $socket;
            clearstatcache();
        }
        return null;
    }

    public function page(): self
    {
        return $this;
    }

    public function context(): self
    {
        return $this;
    }

    private function with(array $options): self
    {
        if ($this->pipes) throw new \LogicException('The page is already open');
        // What the test chose first stays, as in Pest.
        return new self($this->url,$this->context+$options,host:$this->host);
    }

    public function inDarkMode(): self { return $this->with(['colorScheme'=>'dark']); }
    public function inLightMode(): self { return $this->with(['colorScheme'=>'light']); }
    public function withLocale(string $locale): self { return $this->with(['locale'=>$locale]); }
    public function withTimezone(string $timezone): self { return $this->with(['timezoneId'=>$timezone]); }
    public function withUserAgent(string $userAgent): self { return $this->with(['userAgent'=>$userAgent]); }
    // The application of this case, by another name of this machine.
    public function withHost(string $host): self
    {
        if ($this->pipes) throw new \LogicException('The page is already open');
        return new self($this->url,$this->context,host:$host);
    }
    public function geolocation(float $latitude,float $longitude): self
    {
        return $this->with(['geolocation'=>['latitude'=>$latitude,'longitude'=>$longitude],'permissions'=>['geolocation']]);
    }

    public function on(): object
    {
        return new class(self::DEVICES,$this->with(...)) {
            public function __construct(private array $devices,private \Closure $with) {}
            public function __call(string $name,array $args): object
            {
                [$width,$height,$scale,$mobile,$touch]=$this->devices[$name] ?? throw new \BadMethodCallException("Unknown device $name");
                return ($this->with)(['viewport'=>['width'=>$width,'height'=>$height],'deviceScaleFactor'=>$scale,'isMobile'=>$mobile,'hasTouch'=>$touch]);
            }
        };
    }

    // Playwright's own locator, which the page of Pest gives with page()->locator().
    public function locator(string $selector): object
    {
        return new BrowserLocator($this->send(...),[['locator',[$selector]]]);
    }
    public function getByText(string $text,bool $exact=false): object { return $this->locator('html')->root('getByText',[$text,['exact'=>$exact]]); }
    public function getByTestId(string $id): object { return $this->locator('html')->root('getByTestId',[$id]); }
    public function getByRole(string $role,array $options=[]): object { return $this->locator('html')->root('getByRole',[$role,(object)$options]); }

    // Before Pest Browser 5.3 a document has its own errors and logs, and the next one begins without them.
    private const SAID=['assertNoJavaScriptErrors'=>['jsErrors'],'assertNoConsoleLogs'=>['consoleLogs'],'assertNoSmoke'=>['consoleLogs','jsErrors']];

    private static function remembersDocuments(): bool
    {
        $script='Pest\Browser\Playwright\InitScript';
        return !class_exists($script) || defined($script.'::BINDING_NAME');
    }

    private function send(string $method,array $args): mixed
    {
        if (isset(self::SAID[$method]) && !self::remembersDocuments()) {
            $lists=implode(', ',array_map(static fn($name)=>"...(window.__pestBrowser?.$name ?? [])",self::SAID[$method]));
            $found=$this->send('evaluate',["[$lists].map(entry => String(entry.message))"]);
            ++self::$asserted;
            if (!$found) return null;
            fwrite(STDERR,$message="$method: expected nothing, but found ".count($found).': '.implode(', ',$found)."\n");
            throw class_exists(\PHPUnit\Framework\ExpectationFailedException::class) ? new \PHPUnit\Framework\ExpectationFailedException($message) : new \RuntimeException($message);
        }
        if ($this->parent) return $this->parent->sendTo($this->frame,$method,$args);
        return $this->sendTo(0,$method,$args);
    }

    private function sendTo(int $frame,string $method,array $args): mixed
    {
        if (!$this->pipes) $this->start();
        return $this->exchange($method,$args,$frame);
    }

    private function exchange(string $method,array $args,int $frame=0): mixed
    {
        $message=json_encode([$method,$args,$frame,BrowserClient::timeout(),BrowserClient::$once ?? BrowserClient::timeout()],JSON_THROW_ON_ERROR|JSON_PRESERVE_ZERO_FRACTION)."\n";
        while ($message!=='') {
            $written=fwrite($this->pipes[0],$message);
            if (!$written) throw new \RuntimeException('Cannot send browser command');
            $message=substr($message,$written);
        }
        $line=!Registry::$server || Registry::$server->serveUntil($this->pipes[1],180) ? fgets($this->pipes[1]) : false;
        if ($line===false) throw new \RuntimeException("Browser disconnected during $method");
        $reply=json_decode($line,true,512,JSON_THROW_ON_ERROR);
        Registry::$server?->raise();
        if (!isset($reply['error'])) {
            if (str_starts_with($method,'assert')) ++self::$asserted;
            return $reply['value'] ?? null;
        }
        $message=$method.' at '.($reply['url'] ?? $this->url).': '.$reply['error'].Registry::$server?->failure();
        // Rust names only the class of an exception. Say here what the page answered.
        fwrite(STDERR,$message."\n");
        // As in Pest, where a failed action and a failed check are the same exception.
        if (class_exists(\PHPUnit\Framework\ExpectationFailedException::class)) throw new \PHPUnit\Framework\ExpectationFailedException($message);
        throw new \RuntimeException($message);
    }

    public function withKeyDown(string $key,callable $callback): self
    {
        $this->send('keyDown',[$key]);
        try {
            $callback($this);
        } finally {
            $this->send('keyUp',[$key]);
        }
        return $this;
    }

    public function withinFrame(string $selector,callable $callback): self
    {
        $frame=$this->send('frame',[$selector]);
        $callback(new self($this->url,[],$this->parent ?? $this,$frame));
        return $this;
    }

    public function assertRoute(string $route,array $parameters=[]): self
    {
        return $this->assertPathIs(\route($route,$parameters,false));
    }

    public function navigate(string $url,array $options=[]): self
    {
        $this->send('navigate',[self::address($url),(object)$options]);
        return $this;
    }

    // The page's own check compares with ===, so the types that JSON keeps are enough.
    public function assertScript(string $expression,mixed $expected=true): self
    {
        $this->send('assertScript',[$expression,$expected]);
        return $this;
    }

    public function __call(string $method,array $args): mixed
    {
        if (!array_is_list($args)) {
            $names=self::PARAMETERS[$method] ?? throw new \BadMethodCallException("Expected positional arguments for $method");
            $values=[];
            foreach ($args as $name=>$value) {
                $i=is_int($name) ? $name : array_search($name,$names,true);
                if ($i===false) throw new \Error("Unknown named parameter \$$name");
                $values[$i]=$value;
            }
            $args=[];
            for ($i=0;$i<=max(array_keys($values));++$i) $args[]=$values[$i] ?? null;
        }
        $result=$this->send($method,$args);
        return in_array($method,self::READS,true) ? $result : $this;
    }

    public static function closeAll(): void
    {
        // A process that the application forked ends with the pages of its parent, which still uses them.
        if (self::$owner!==getmypid()) return;
        foreach (self::$open as $page) {
            if (!$page->process) {
                // The host ends its side when the page is closed: it can ask nothing of the next server of this port.
                $socket=$page->pipes[0];
                stream_socket_shutdown($socket,STREAM_SHUT_WR);
                while (!feof($socket) && !stream_get_meta_data($socket)['timed_out']) fread($socket,8192);
                fclose($socket);
                continue;
            }
            fclose($page->pipes[0]);
            fclose($page->pipes[1]);
            proc_close($page->process);
        }
        self::$open=[];
    }
}

final class BrowserLocator
{
    private const array STEPS=['locator','first','last','nth','getByText','getByRole','getByTestId','getByLabel','getByPlaceholder','getByAltText','getByTitle','filter'];

    public function __construct(private \Closure $send,private array $steps) {}

    public function root(string $method,array $args): self
    {
        return new self($this->send,[[$method,$args]]);
    }

    public function steps(): array
    {
        return $this->steps;
    }

    public function dragTo(self $target,array $options=[]): void
    {
        ($this->send)('locator',[$this->steps,'dragTo',[$target->steps(),(object)$options]]);
    }

    public function __call(string $method,array $args): mixed
    {
        if (!in_array($method,self::STEPS,true)) return ($this->send)('locator',[$this->steps,$method,$args]);
        if (in_array($method,['getByText','getByLabel','getByPlaceholder','getByAltText','getByTitle'],true)) $args=[$args[0],['exact'=>$args[1] ?? false]];
        return new self($this->send,[...$this->steps,[$method,$args]]);
    }
}

// Existing application helpers can retain their page parameter type hints.
foreach (['PendingAwaitablePage','AwaitableWebpage','Webpage'] as $name) {
    $type='Pest\\Browser\\Api\\'.$name;
    if (class_exists($type,false)) throw new \LogicException('Browser plugin already loaded');
    class_alias(BrowserPage::class,$type);
}
// What Pest adds to a test case: visit() and $this->visit() of the code of the project that PHP runs.
trait BrowserVisits
{
    public function __markAsBrowserTest(): void {}

    public function visit(array|string $url,array $options=[]): BrowserPage
    {
        if (is_array($url)) throw new \LogicException('Expected one page');
        return BrowserPage::visit($url,$options);
    }
}
// Pest's Playwright, for Pest.php and for the code of a test: what pest()->browser() sets.
final class BrowserClient
{
    public static ?int $once=null;

    public static function setTimeout(int $timeout): void
    {
        BrowserPage::$settings['timeout']=$timeout;
        self::$once=null;
    }
    public static function timeout(): int { return BrowserPage::$settings['timeout'] ?? 5000; }
    // As in Pest, only for what it does not repeat: a click, but not a check.
    public static function usingTimeout(int $timeout,callable $callback): mixed
    {
        $before=self::$once;
        self::$once=$timeout;
        try { return $callback(); } finally { self::$once=$before; }
    }
    public static function setDefaultBrowserType(\Pest\Browser\Enums\BrowserType $type): void
    {
        if ($type!==\Pest\Browser\Enums\BrowserType::CHROME) throw new \LogicException('Expected Chrome');
    }
    public static function setColorScheme(\Pest\Browser\Enums\ColorScheme $scheme): void { BrowserPage::$settings['colorScheme']=$scheme->value; }
    public static function setUserAgent(string $agent): void { BrowserPage::$settings['userAgent']=$agent; }
    public static function setHost(?string $host): void { if ($host!==null) throw new \LogicException('Expected the default host'); }
    // How a person watches the run.
    public static function headed(): void {}
    public static function setShouldDebugAssertions(): void {}
    public static function setShouldDiffOnScreenshotAssertions(): void {}
    public static function defaultBrowserType(): \Pest\Browser\Enums\BrowserType { return \Pest\Browser\Enums\BrowserType::CHROME; }
}
if (class_exists('Pest\\Browser\\Playwright\\Playwright',false)) throw new \LogicException('Browser plugin already loaded');
class_alias(BrowserClient::class,'Pest\\Browser\\Playwright\\Playwright');
if (trait_exists('Pest\\Browser\\Browsable',false)) throw new \LogicException('Browser plugin already loaded');
class_alias(BrowserVisits::class,'Pest\\Browser\\Browsable');
register_shutdown_function(BrowserPage::closeAll(...));
