<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Name, Identifier, Scalar as S};

// Names that belong to one application, such as its role helpers. They stay in a
// JSON file of that application: LARAVEL_TEST_PROJECT_NAMES or laravel-test.names.json.
function projectNames(string $group): array
{
    static $read=[];
    $path=getenv('LARAVEL_TEST_PROJECT_NAMES') ?: getcwd().'/laravel-test.names.json';
    if (!isset($read[$path])) {
        if (!is_file($path) && getenv('LARAVEL_TEST_PROJECT_NAMES')) throw new RuntimeException('Missing configured project names');
        $names=is_file($path) ? json_decode((string)file_get_contents($path),true,16,JSON_THROW_ON_ERROR) : [];
        if (!is_array($names)) throw new RuntimeException('Expected an object of project names');
        $read[$path]=$names;
    }
    $names=$read[$path][$group] ?? [];
    if (!is_array($names)) throw new RuntimeException('Expected a list or an object in '.$group);
    return $names;
}

function browserContextCall($x): bool
{
    return $x instanceof E\MethodCall && $x->var instanceof E\Variable &&
        $x->var->name==='this' && $x->name instanceof Identifier;
}

// Whether a host of the project has a port: another server, that of a frontend of its own. Its URLs and its sign-ins
// are then of the project's methods, and not the frontend of PEST_FRONTEND_URL nor the role adapter.
function projectFrontend(): bool
{
    return getenv('LARAVEL_TEST_BROWSER_SERVER')==='case' && array_any(projectNames('hosts'),static fn($host)=>is_string($host) && str_contains($host,':'));
}

// The methods whose URL is one of the frontend of PEST_FRONTEND_URL.
function browserFrontendCall(E\MethodCall $x): bool
{
    return !projectFrontend() && in_array((string)$x->name,['frontendUrl','platformFrontendUrl','frontendSignInEntrypoint'],true);
}

// How long a check of a page waits, in milliseconds: Pest's own time, or pest()->browser()->timeout().
final class BrowserWait
{
    public static int $timeout=5000;

    public static function limit(): string
    {
        return self::$timeout.'.0';
    }
}

// Pest defaults goto to waiting for load. Only emit explicit options
// that Playwright can honor on the same tab.
function browserGotoArguments(E\MethodCall $call): array
{
    $args=argsOf($call,count($call->args));
    must(count($args)===1 || count($args)===2,$call,'expected a driver URL and optional load settings');
    if (!isset($args[1])) return [$args[0],null];
    must($args[1] instanceof E\Array_,$call,'expected literal goto settings');
    $seen=[];
    $settings='';
    foreach ($args[1]->items as $item) {
        must($item && !$item->unpack && !$item->byRef && $item->key instanceof S\String_ &&
            !isset($seen[$item->key->value]),$call,'invalid goto option');
        $key=$item->key->value;
        $seen[$key]=true;
        if ($key==='waitUntil') {
            $state=match (lit($item->value)) {
                'commit'=>'Commit','domcontentloaded'=>'DomContentLoaded',
                'load'=>'Load','networkidle'=>'NetworkIdle',
                default=>throw new DomainException('unsupported goto wait state'),
            };
            $settings.='.wait_until(pw::WaitUntil::'.$state.')';
        } elseif ($key==='timeout' && $item->value instanceof E\StaticCall && $item->value->class instanceof Name && !$item->value->args &&
            ltrim((string)$item->value->class->getAttribute('resolvedName',$item->value->class),'\\')==='Pest\\Browser\\Playwright\\Playwright' &&
            $item->value->name instanceof Identifier && (string)$item->value->name==='timeout') {
            $settings.='.timeout(std::time::Duration::from_millis('.BrowserWait::$timeout.'))';
        } else {
            must($key==='timeout' && $item->value instanceof S\Int_ && $item->value->value>=1 &&
                $item->value->value<=3600000,$call,'expected bounded goto timeout in milliseconds');
            $settings.='.timeout(std::time::Duration::from_millis('.$item->value->value.'))';
        }
    }
    return [$args[0],$settings==='' ? null : 'pw::GotoOptions::new()'.$settings];
}

// Concatenation is left associative. Peel off the trusted origin, keeping
// the path fragments in their original evaluation order.
function browserFrontendPath(E $url): ?E
{
    if (projectFrontend()) return null;
    $parts=[];
    while ($url instanceof E\BinaryOp\Concat) {
        $parts[]=$url->right;
        $url=$url->left;
    }
    if (!$parts || !$url instanceof E\StaticCall || !$url->class instanceof Name ||
        (string)$url->class->getAttribute('resolvedName',$url->class)!=='Tests\\Support\\BrowserEnv' ||
        !$url->name instanceof Identifier || (string)$url->name!=='frontendUrl' || $url->args) return null;
    $path=array_pop($parts);
    while ($parts) $path=new E\BinaryOp\Concat($path,array_pop($parts));
    return $path;
}

function frontendVisit(E $url, ?BrowserPages $pages=null, bool $platform=false): ?string
{
    if (projectFrontend()) return null;
    if (browserContextCall($url)) {
        if ((string)$url->name==='frontendSignInEntrypoint') {
            argsOf($url,0);
            return '/api/auth/csrf';
        }
        if ((string)$url->name==='frontendUrl' || ($platform && (string)$url->name==='platformFrontendUrl')) {
            if (!$url->args) return '/';
            [$arg] = argsOf($url,1);
            $path = lit($pages?->constantArgument($arg) ?? $arg);
            must(!str_starts_with($path,'//') && !str_contains($path,'://'),$url,'invalid frontend path');
            return pathOf(new S\String_('/'.ltrim($path,'/')),false);
        }
    }
    if ($path=browserFrontendPath($url)) {
        $suffix='';
        while ($path instanceof E\BinaryOp\Concat) {
            $suffix=lit($pages?->constantArgument($path->right) ?? $path->right).$suffix;
            $path=$path->left;
        }
        $prefix=lit($pages?->constantArgument($path) ?? $path);
        return pathOf(new S\String_($prefix.$suffix,$url->getAttributes()),false);
    }
    return null;
}

// Collect only setup calls before the first request. Never hoist a later
// fake past application effects or silently discard a response map.
function browserFake(E $call, array &$fakes): bool
{
    if (!$call instanceof E\StaticCall || !$call->class instanceof Name ||
        !$call->name instanceof Identifier || (string)$call->name!=='fake') return false;
    $name = (string)$call->class->getAttribute('resolvedName',$call->class);
    $kind = match ($name) {
        'Illuminate\\Support\\Facades\\Notification'=>'notification',
        'Illuminate\\Support\\Facades\\Mail'=>'mail',
        'Illuminate\\Support\\Facades\\Queue'=>'queue',
        'Illuminate\\Support\\Facades\\Bus'=>'bus',
        'Illuminate\\Support\\Facades\\Http'=>'http',
        'Illuminate\\Support\\Facades\\Storage'=>'storage',
        default=>null,
    };
    if ($kind===null && in_array($name,['Notification','Mail','Queue','Storage','Http','Bus'],true)) $kind = strtolower($name);
    must($kind!==null,$call,'unknown browser fake');
    if ($kind==='http' && $call->args) {
        [$map]=argsOf($call,1);
        must(!$fakes['http'] && $map instanceof E\Array_ && $map->items,$call,'expected HTTP response map');
        $fakes['http']=true;
    } elseif ($kind==='bus') {
        [$jobs]=argsOf($call,1);
        must(!$fakes['bus'] && $jobs instanceof E\Array_ && $jobs->items,$call,'expected selective bus fake');
        foreach ($jobs->items as $item) {
            $job=$item->value ?? null;
            must($item && !$item->key && !$item->byRef && !$item->unpack &&
                $job instanceof E\ClassConstFetch && $job->class instanceof Name && $job->name instanceof Identifier &&
                (string)$job->name==='class',$call,'expected job class list');
            $name=(string)$job->class->getAttribute('resolvedName',$job->class);
            must(!in_array(strtolower($name),['self','static','parent'],true),$job,'expected job class');
            $fakes['bus'][]=$name;
        }
    } elseif ($kind==='storage') {
        [$arg] = argsOf($call,1);
        $disk = lit($arg);
        must(preg_match('/^[A-Za-z0-9_-]+$/D',$disk) && !in_array($disk,$fakes['storage'],true),
            $call,'invalid or duplicate fake disk');
        $fakes['storage'][] = $disk;
    } else {
        argsOf($call,0);
        must(!$fakes[$kind],$call,'duplicate browser fake');
        $fakes[$kind] = true;
    }
    return true;
}

// The methods that sign in with a user of the test, which the adapter gets by its address.
function browserSignIn(string $name): bool
{
    return in_array($name,[...(projectFrontend() ? [] : ['signInThroughFrontend','signInThroughFrontendUi']),...projectNames('sign_in_roles')],true);
}

// Whether the project's role adapter signs in for this method of the test case.
function browserRoleName(string $name): bool
{
    if ($name==='browsingAsGuest') return true;
    return (browserSignIn($name) || array_any(['module_roles','plain_roles','admin_roles','employee_roles','platform_roles'],static fn($group)=>in_array($name,projectNames($group),true))) &&
        browserRoleSource()!==null;
}

function browserRole(E\MethodCall $call, ?string $page): array
{
    $method = (string)$call->name;
    $employee=in_array($method,projectNames('employee_roles'),true);
    $staff=in_array($method,projectNames('platform_roles'),true);
    if ($employee || $staff || browserSignIn($method)) {
        must(browserRoleSource()!==null && getenv('LARAVEL_TEST_ROLE_MODELS')==='before',
            $call,'a provisioned browser model is required');
        $names=$staff ? (projectNames('platform_parameters') ?: ['page','role','email']) :
            ($employee ? (projectNames('employee_parameters') ?: ['page','account','scope','email']) : (projectNames('sign_in_parameters') ?: ['page','user']));
        $args=[];
        $named=false;
        foreach ($call->args as $i=>$arg) {
            must($arg instanceof PhpParser\Node\Arg && !$arg->byRef && !$arg->unpack,$call,'invalid role model');
            if ($arg->name) {
                $named=true;
                $i=array_search((string)$arg->name,$names,true);
            } else must(!$named,$call,'positional after named argument');
            must($i!==false && isset($names[$i]) && !isset($args[$i]),$call,'unknown or duplicate role parameter');
            $args[$i]=$arg->value;
        }
        if ($staff) {
            must($page!==null && ($args[0] ?? null) instanceof E\Variable && $args[0]->name===$page,
                $call,'expected current platform page');
            [$type,$cases]=projectNames('platform_enum')+[null,[]];
            must(is_string($type) && is_array($cases) && $cases,$call,'expected platform roles in the project names');
            $role=$args[1] ?? new E\ClassConstFetch(new Name\FullyQualified($type),$cases[0]);
            must($role instanceof E\ClassConstFetch && $role->class instanceof Name &&
                (string)$role->class->getAttribute('resolvedName',$role->class)===$type &&
                $role->name instanceof Identifier && in_array((string)$role->name,$cases,true),
                $call,'expected platform role fixture');
            return [$method,$args[2] ?? null,new E\Array_([]),[$role]];
        }
        must($page!==null && ($args[0] ?? null) instanceof E\Variable && $args[0]->name===$page &&
            isset($args[1]) && (!$employee || isset($args[2])),$call,'expected current page and fixture model');
        return [$method,$args[3] ?? null,new E\Array_([]),$employee ? [$args[1],$args[2]] : [$args[1]]];
    }
    $modulesAllowed = in_array($method,projectNames('module_roles'),true);
    $admin = in_array($method,projectNames('admin_roles'),true);
    must($modulesAllowed || $admin || in_array($method,projectNames('plain_roles'),true),
        $call,'unsupported browser role');
    $names=$admin ? ['email','page'] : (projectNames('role_parameters') ?: ['page','email','modules']);
    $args=[];
    $named=false;
    foreach ($call->args as $i=>$arg) {
        must($arg instanceof PhpParser\Node\Arg && !$arg->unpack && !$arg->byRef,$call,'unsupported role argument');
        if ($arg->name) {
            $named=true;
            $i=array_search((string)$arg->name,$names,true);
        } else must(!$named,$call,'positional after named argument');
        must($i!==false && isset($names[$i]) && !isset($args[$i]) && ($i!==2 || $modulesAllowed),
            $call,'unknown or duplicate role argument');
        $args[$i]=$arg->value;
    }
    must($page!==null && count($args)>=1 && count($args)<=($modulesAllowed?3:2),$call,'expected role on current frontend page');
    $screen = $args[$admin?1:0] ?? null;
    must($screen instanceof E\Variable && $screen->name===$page,$call,'role requires current frontend page');
    $email = $args[$admin?0:1] ?? null;
    $modules=$args[2] ?? new E\Array_([]);
    if ($modules instanceof E\Array_) {
        foreach ($modules->items as $item) {
            // The shared array compiler expands spreads in PHP. Validate the
            // resulting list before either the fixture or UI receives it.
            must($item && !$item->key && !$item->byRef,$call,'invalid module');
        }
    }
    must(browserRoleSource()!==null,$call,'missing tests/support/browser_roles.rs');
    return [$method,$email,$modules];

}

function browserRoleSource(): ?string
{
    $path = getenv('LARAVEL_TEST_BROWSER_ROLES') ?: getcwd().'/tests/support/browser_roles.rs';
    if (!is_file($path) && getenv('LARAVEL_TEST_BROWSER_ROLES')) throw new RuntimeException('Missing configured role source');
    return is_file($path) ? $path : null;
}

// Resolve each role argument once. Preserve the original PHP values for the
// application model hook and pass only public enum values to the UI adapter.
trait BrowserRoleBinding
{
    // Only immutable Laravel response fixtures can be replayed independently
    // on every HTTP request. Keep pattern order and let Laravel match URLs.
    private function browserResponses(E\StaticCall $call): void
    {
        [$map]=argsOf($call,1);
        $items=[];
        foreach ($map->items as $item) {
            $response=$item->value ?? null;
            must($item && !$item->byRef && !$item->unpack && $item->key instanceof S\String_ &&
                $item->key->value!=='' && !is_numeric($item->key->value) && !isset($items[$item->key->value]) &&
                $response instanceof E\StaticCall && $response->class instanceof Name &&
                $this->name($response->class)===$this->name($call->class) &&
                $response->name instanceof Identifier && (string)$response->name==='response' &&
                in_array(count($response->args),[1,2],true),$call,'expected fixed HTTP response');
            $args=argsOf($response,count($response->args));
            $status=$args[1] ?? new S\Int_(200);
            must(($args[0] instanceof S\String_ || $args[0] instanceof E\Array_) && $this->literalValue($args[0]) &&
                $status instanceof S\Int_ && $status->value>=100 && $status->value<=599,
                $response,'expected literal response body and status');
            $entry=clone $item;
            $entry->value=new E\Array_([new PhpParser\Node\ArrayItem($args[0]),new PhpParser\Node\ArrayItem($status)]);
            $items[$item->key->value]=$entry;
        }
        $this->invoke('browserHttpResponses($args[0])',[$this->value(new E\Array_(array_values($items)))]);
    }

    // A fake installed after the last UI action belongs to the direct
    // Laravel request. Keep it at the call site in the PHP test process.
    private function localReportDisk(array $body, int $index): bool
    {
        $fake=$body[$index]->expr ?? null;
        if (!$fake instanceof E\StaticCall || !$fake->class instanceof Name ||
            !$fake->name instanceof Identifier || (string)$fake->name!=='fake' ||
            $this->name($fake->class)!=='\\Illuminate\\Support\\Facades\\Storage') return false;
        $tail=array_slice($body,$index+1);
        $park=end($tail)->expr ?? null;
        if (browserContextCall($park) && (string)$park->name==='parkBrowserPage') array_pop($tail);
        $check=$tail[0]->expr ?? null;
        if (!$check instanceof E\MethodCall || !$check->name instanceof Identifier ||
            (string)$check->name!=='assertRedirect' || !$check->var instanceof E\MethodCall ||
            !$check->var->name instanceof Identifier || (string)$check->var->name!=='get' ||
            !browserContextCall($check->var->var) || (string)$check->var->var->name!=='actingAs') return false;
        foreach (array_slice($tail,1) as $stmt) {
            $root=$stmt->expr ?? null;
            while ($root instanceof E\MethodCall || $root instanceof E\PropertyFetch) $root=$root->var;
            if (!called($root,['expect'])) return false;
        }
        if ((new PhpParser\NodeFinder)->findFirst($tail,fn($node)=>$node instanceof E\Variable &&
            $this->browser->browserArgument($node))) return false;
        [$disk]=argsOf($fake,1);
        must($disk instanceof S\String_ && preg_match('/^[A-Za-z0-9_-]+$/D',$disk->value),$fake,'invalid local disk');
        $this->value($fake);
        return true;
    }

    private function compileRole(?string $dest, array $role): void
    {
        [$name,$email,$modules]=$role;
        if (isset($role[3])) {
            $this->context=true;
            $values=array_map($this->value(...),$role[3]);
            $platform=in_array($name,projectNames('platform_roles'),true);
            $provision=$platform || in_array($name,projectNames('employee_roles'),true);
            if ($provision) {
                $values[]=$email ? $this->value($email) : 'Null';
                $factory=$platform ? 'browserPlatformModel' : 'browserEmployeeModel';
                $model=$this->invoke('context()->'.$factory.'(...$args)',$values);
                if ($dest!==null) $this->assignLocal($dest,$model);
            } else $model=$values[0];
            $address=$this->invoke('context()->browserFixtureAddress($args[0])',[$dest!==null && $provision ? $model.'.clone()' : $model]);
            $this->lines[]='let (email, _) = role_inputs(&'.$address.', Array(vec![]))?;';
            if ($name==='browserContextAdmin') {
                $this->lines[]='browser_roles::prepare_panel_admin(&browser, email.ok_or("missing fixture address")?).await?;';
                return;
            }
            $this->lines[]='browser_roles::sign_in(&browser, &page, '.quoteRs($name).
                ', email, &[]).await.expect("browser fixture sign-in");';
            return;
        }
        $moduleValue=$modules instanceof E\Array_ && !$modules->items ? 'Array(vec![])' : null;
        $address=$email ? $this->value($email) : 'Null';
        $original=$moduleValue ?? $this->value($modules);
        $this->lines[]='let role_email = '.$address.';';
        $this->lines[]='let role_modules = '.$original.';';
        $normalized='role_modules.clone()';
        if (!$modules instanceof E\Array_ || array_filter($modules->items,static fn($item)=>$item->unpack || !$item->value instanceof S\String_)) {
            $normalized=$this->invoke('browserModules($args[0])',[$normalized]);
        }
        if (getenv('LARAVEL_TEST_ROLE_MODELS')==='before') {
            $this->context=true;
            $model=$this->invoke('context()->browserRoleModel(...$args)',
                ['text('.quoteRs($name).')','role_email.clone()','role_modules.clone()']);
            if ($dest!==null) $this->assignLocal($dest,$model);
        }
        $this->lines[]='let (email, modules) = role_inputs(&role_email, '.$normalized.')?;';
        $this->lines[]='let module_refs: Vec<&str> = modules.iter().map(String::as_str).collect();';
        $this->lines[]='browser_roles::sign_in(&browser, &page, '.quoteRs($name).
            ', email, &module_refs).await.expect("browser role sign-in");';
        if ($dest!==null && getenv('LARAVEL_TEST_ROLE_MODELS')==='1') {
            $this->context=true;
            $this->assignLocal($dest,$this->invoke('context()->browserRoleModel(...$args)',
                ['text('.quoteRs($name).')','role_email','role_modules']));
        }
    }
}
