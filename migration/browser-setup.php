<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Name, Identifier, Scalar as S};

function browserContextCall($x): bool
{
    return $x instanceof E\MethodCall && $x->var instanceof E\Variable &&
        $x->var->name==='this' && $x->name instanceof Identifier;
}

function frontendVisit(E $url): ?string
{
    if (browserContextCall($url)) {
        if ((string)$url->name==='frontendSignInEntrypoint') {
            argsOf($url,0);
            return '/api/auth/csrf';
        }
        if ((string)$url->name==='frontendUrl') {
            if (!$url->args) return '/';
            [$arg] = argsOf($url,1);
            $path = lit($arg);
            must(!str_starts_with($path,'//') && !str_contains($path,'://'),$url,'invalid frontend path');
            return pathOf(new S\String_('/'.ltrim($path,'/')),false);
        }
    }
    if ($url instanceof E\BinaryOp\Concat && $url->left instanceof E\StaticCall) {
        $base = $url->left;
        if ($base->class instanceof Name && (string)$base->class->getAttribute('resolvedName',$base->class)==='Tests\\Support\\BrowserEnv' &&
            $base->name instanceof Identifier && (string)$base->name==='frontendUrl' && !$base->args) {
            return pathOf($url->right,false);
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
        'Illuminate\\Support\\Facades\\Http'=>'http',
        'Illuminate\\Support\\Facades\\Storage'=>'storage',
        default=>null,
    };
    must($kind!==null,$call,'unknown browser fake');
    if ($kind==='storage') {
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

function browserRole(E\MethodCall $call, ?string $page): string
{
    $method = (string)$call->name;
    $modulesAllowed = in_array($method,['browsingAsCompanyUser','browsingAsLawFirmUser','browsingAsAdvisor','browsingAsTaxi'],true);
    $admin = $method==='browsingAsAdmin';
    must($modulesAllowed || $admin || in_array($method,['browsingAsAdvisorExport','browsingAsAdvisoryFirmExport',
        'browsingAsReadOnlyVisitor','browsingAsSingleBranchEmployee','browsingAsOwnerWithoutPlanModules'],true),
        $call,'unsupported browser role');
    $args = argsOf($call,count($call->args));
    must($page!==null && count($args)>=1 && count($args)<=($modulesAllowed?3:2),$call,'expected role on current frontend page');
    $screen = $args[$admin?1:0] ?? null;
    must($screen instanceof E\Variable && $screen->name===$page,$call,'role requires current frontend page');
    $email = $args[$admin?0:1] ?? null;
    $address = $email ? 'Some('.quoteRs(lit($email)).')' : 'None';
    $modules = [];
    if (isset($args[2])) {
        must($args[2] instanceof E\Array_,$call,'expected literal modules');
        foreach ($args[2]->items as $item) {
            must($item && !$item->key && !$item->unpack && !$item->byRef,$call,'invalid module');
            $modules[] = quoteRs(lit($item->value));
        }
    }
    must(browserRoleSource()!==null,$call,'missing tests/support/browser_roles.rs');
    return 'browser_roles::sign_in(&app, &page, '.quoteRs($method).', '.$address.', &['.implode(', ',$modules).']).await.expect("browser role sign-in");';
}

function browserRoleSource(): ?string
{
    $path = getcwd().'/tests/support/browser_roles.rs';
    return is_file($path) ? $path : null;
}
