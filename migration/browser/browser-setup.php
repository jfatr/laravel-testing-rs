<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Name, Identifier, Scalar as S};

function browserContextCall($x): bool
{
    return $x instanceof E\MethodCall && $x->var instanceof E\Variable &&
        $x->var->name==='this' && $x->name instanceof Identifier;
}

function frontendVisit(E $url, ?BrowserPages $pages=null, bool $platform=false): ?string
{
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
    if ($url instanceof E\BinaryOp\Concat && $url->left instanceof E\StaticCall) {
        $base = $url->left;
        if ($base->class instanceof Name && (string)$base->class->getAttribute('resolvedName',$base->class)==='Tests\\Support\\BrowserEnv' &&
            $base->name instanceof Identifier && (string)$base->name==='frontendUrl' && !$base->args) {
            return pathOf($pages?->constantArgument($url->right) ?? $url->right,false);
        }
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
        'Illuminate\\Support\\Facades\\Mail'=>'mail',
        'Illuminate\\Support\\Facades\\Queue'=>'queue',
        'Illuminate\\Support\\Facades\\Bus'=>'bus',
        'Illuminate\\Support\\Facades\\Http'=>'http',
        'Illuminate\\Support\\Facades\\Storage'=>'storage',
        default=>null,
    };
    if ($kind===null && in_array($name,['Mail','Queue','Storage','Http','Bus'],true)) $kind = strtolower($name);
    must($kind!==null,$call,'unknown browser fake');
    if ($kind==='bus') {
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

function browserRole(E\MethodCall $call, ?string $page): array
{
    $method = (string)$call->name;
    if (in_array($method,['signInThroughFrontend','signInThroughFrontendUi','browsingAsCompanyEmployee','browsingAsPlatformStaff'],true)) {
        must(browserRoleSource()!==null && getenv('LARAVEL_TEST_ROLE_MODELS')==='before',
            $call,'a provisioned browser model is required');
        $employee=$method==='browsingAsCompanyEmployee';
        $staff=$method==='browsingAsPlatformStaff';
        $names=$staff ? ['page','platformRole','email'] :
            ($employee ? ['page','company','assignedBranch','email'] : ['page','user']);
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
            $type='App\\Enums\\Permission\\PlatformRoleEnum';
            $role=$args[1] ?? new E\ClassConstFetch(new Name\FullyQualified($type),'ADMIN');
            must($role instanceof E\ClassConstFetch && $role->class instanceof Name &&
                (string)$role->class->getAttribute('resolvedName',$role->class)===$type &&
                $role->name instanceof Identifier && in_array((string)$role->name,['ADMIN','COMMERCIAL'],true),
                $call,'expected platform role fixture');
            return [$method,$args[2] ?? null,new E\Array_([]),[$role]];
        }
        must($page!==null && ($args[0] ?? null) instanceof E\Variable && $args[0]->name===$page &&
            isset($args[1]) && (!$employee || isset($args[2])),$call,'expected current page and fixture model');
        return [$method,$args[3] ?? null,new E\Array_([]),$employee ? [$args[1],$args[2]] : [$args[1]]];
    }
    $modulesAllowed = in_array($method,['browsingAsCompanyUser','browsingAsLawFirmUser','browsingAsAdvisor','browsingAsTaxi'],true);
    $admin = $method==='browsingAsAdmin';
    must($modulesAllowed || $admin || in_array($method,['browsingAsAdvisorExport','browsingAsAdvisoryFirmExport',
        'browsingAsReadOnlyVisitor','browsingAsSingleBranchEmployee','browsingAsOwnerWithoutPlanModules'],true),
        $call,'unsupported browser role');
    $names=$admin ? ['email','page'] : ['page','email','contractedModules'];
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
            must($item && !$item->key && !$item->unpack && !$item->byRef,$call,'invalid module');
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
            $provision=in_array($name,['browsingAsCompanyEmployee','browsingAsPlatformStaff'],true);
            if ($provision) {
                $values[]=$email ? $this->value($email) : 'Null';
                $factory=$name==='browsingAsPlatformStaff' ? 'browserPlatformModel' : 'browserEmployeeModel';
                $model=$this->invoke('context()->'.$factory.'(...$args)',$values);
                if ($dest!==null) $this->assignLocal($dest,$model);
            } else $model=$values[0];
            $address=$this->invoke('context()->browserFixtureAddress($args[0])',[$dest!==null && $provision ? $model.'.clone()' : $model]);
            $this->lines[]='let (email, _) = role_inputs(&'.$address.', Array(vec![]))?;';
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
        if (!$modules instanceof E\Array_ || array_filter($modules->items,static fn($item)=>!$item->value instanceof S\String_)) {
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
