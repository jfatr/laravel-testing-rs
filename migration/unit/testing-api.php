<?php
declare(strict_types=1);

use PhpParser\Node\{Arg, Identifier, Name};
use PhpParser\Node\Expr as E;
use PhpParser\Node\Scalar as S;

// Writes requests, response and database assertions with Laravel Rust's
// testing API (unit/testing.rs) instead of PHP. What has no equivalent returns null.
// arg!(...) and json_arg!(...) are for RustSource, which writes the final form.
trait UnitTestingApi
{
    public bool $testingApi = false;
    // Whether a loop or a closure is tried in Rust before PHP.
    private bool $rustFirst = true;
    // The last closure given to PHP: its code, how many values it takes and whether it has a `$this` of its own.
    private array $nativePhp = ['',0,false];

    private function prefersRust(): bool
    {
        return $this->testingApi && $this->rustFirst && !$this->browser;
    }

    // What Rust gives, or null with nothing changed when it has no form for it.
    private function attempt(Closure $rust): mixed
    {
        $before = $this->state();
        try {
            return $rust();
        } catch (DomainException) {
            $this->restore($before);
            return null;
        }
    }

    private function state(): array
    {
        static $names = null;
        $names ??= array_flip(array_map(static fn($property)=>$property->name,array_filter((new ReflectionClass(self::class))->getProperties(),
            static fn($property)=>!$property->isStatic() && !$property->isReadOnly())));
        return array_intersect_key(get_object_vars($this),$names);
    }

    private function restore(array $state): void
    {
        foreach ($state as $name=>$value) $this->$name = $value;
    }

    private function cloned(PhpParser\Node $node): PhpParser\Node
    {
        return (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor))->traverse([$node])[0];
    }
    private array $responseVariables = [];
    private array $componentVariables = [];

    // Assertions of Illuminate\Testing\TestResponse and the macros that Inertia gives it. Laravel's own
    // method runs in PHP, and what it throws fails the case.
    private const array RESPONSE_CHECKS = ['assertCookie','assertCookieExpired','assertCookieNotExpired','assertDontSeeHtml',
        'assertExactJsonStructure','assertHeaderContains','assertInvalid','assertJsonIsArray','assertJsonIsObject','assertJsonMissingPaths',
        'assertJsonPathCanonicalizing','assertJsonPaths','assertJsonPathsCanonicalizing','assertLocation','assertNotStreamed','assertOnlyInvalid',
        'assertPlainCookie','assertRedirectBack','assertRedirectBackWithErrors','assertRedirectBackWithoutErrors','assertRedirectToAction',
        'assertRedirectToSignedRoute','assertSeeHtml','assertSeeHtmlInOrder','assertSeeInOrder','assertSeeTextInOrder','assertSessionDoesntHaveErrors',
        'assertSessionHas','assertSessionHasAll','assertSessionHasErrors','assertSessionHasInput','assertSessionMissing','assertSessionMissingInput',
        'assertSimilarJson','assertStreamed','assertStreamedContent','assertStreamedJsonContent','assertSuccessfulPrecognition','assertValid',
        'assertViewHasAll','assertViewIs','assertViewMissing','assertInertia','assertInertiaFlash','assertInertiaFlashMissing',
        'assertSeeLivewire','assertDontSeeLivewire'];

    private const array STATUS_CHECKS = ['assertOk','assertCreated','assertAccepted','assertMovedPermanently','assertFound',
        'assertNotModified','assertTemporaryRedirect','assertPermanentRedirect','assertBadRequest','assertUnauthorized',
        'assertPaymentRequired','assertForbidden','assertNotFound','assertMethodNotAllowed','assertNotAcceptable',
        'assertRequestTimeout','assertConflict','assertGone','assertUnsupportedMediaType','assertUnprocessable',
        'assertFailedDependency','assertTooManyRequests','assertInternalServerError','assertServiceUnavailable',
        'assertSuccessful','assertClientError','assertServerError'];
    private const array REQUESTS = ['get'=>'get','post'=>'post','put'=>'put','patch'=>'patch','delete'=>'delete',
        'getJson'=>'get','postJson'=>'post','putJson'=>'put','patchJson'=>'patch','deleteJson'=>'delete'];
    // These return the test case, so a chain can go on to its request.
    private const array PREPARES = ['withHeader','withHeaders','withToken','withBasicAuth','withSession','withCookie','withCookies',
        'withUnencryptedCookie','withServerVariables','withCredentials','withoutMiddleware','withoutExceptionHandling','withExceptionHandling',
        'followingRedirects','from','fromRoute','flushHeaders','withoutToken','withoutVite'];

    private const array JSON_API = ['query'=>'query','filter'=>'filter','page'=>'page','withData'=>'data','withJson'=>'json',
        'withPayload'=>'payload','withHeaders'=>'headers','accept'=>'accept','contentType'=>'content_type'];
    // laravel-json-api's assertions: the most arguments that Rust's have.
    private const array DOCUMENT_CHECKS = ['assertFetchedOne'=>1,'assertFetchedOneExact'=>1,'assertFetchedMany'=>1,'assertFetchedManyExact'=>1,
        'assertFetchedManyInOrder'=>1,'assertFetchedNone'=>0,'assertFetchedNull'=>0,'assertFetchedToOne'=>1,'assertFetchedToMany'=>1,
        'assertFetchedToManyInOrder'=>1,'assertCreatedWithServerId'=>2,'assertCreatedWithClientId'=>2,'assertError'=>2,'assertHasError'=>2,
        'assertErrorStatus'=>1,'assertIsIncluded'=>2,'assertIncluded'=>1,'assertDoesntHaveIncluded'=>0,'assertMeta'=>1,
        'assertExactMeta'=>1,'assertDoesntHaveMeta'=>0];

    private static function plainArguments($call): ?array
    {
        $args = [];
        foreach ($call->args as $arg) {
            if (!$arg instanceof Arg || $arg->name || $arg->unpack || $arg->byRef || $arg->value instanceof E\Assign) return null;
            $args[] = $arg->value;
        }
        return $args;
    }

    private static function isTestCase($x): bool
    {
        return ($x instanceof E\Variable && $x->name==='this') || (called($x,['test']) && !$x->args);
    }

    private function arg($x): string
    {
        return 'arg!('.$this->value($x).')';
    }

    private function borrowed($x): string
    {
        return '&'.preg_replace('/\.clone\(\)$/D','',$this->value($x));
    }

    private function nativeRequest(E\MethodCall $x): ?string
    {
        $name = (string)$x->name;
        $verb = self::REQUESTS[$name] ?? null;
        $args = $verb===null ? null : self::plainArguments($x);
        if (!$args || isset($this->activeTraitMethods[$name])) return null;
        $actor = null;
        $prepares = [];
        for ($base=$x->var; $base instanceof E\MethodCall; $base=$base->var) {
            if (!$base->name instanceof Identifier || self::plainArguments($base)===null || isset($this->activeTraitMethods[(string)$base->name])) return null;
            if ((string)$base->name==='actingAs' && !$actor && in_array(count($base->args),[1,2],true)) $actor = $base;
            elseif (in_array((string)$base->name,self::PREPARES,true)) array_unshift($prepares,$base);
            else return null;
        }
        if (!self::isTestCase($base)) return null;
        $json = str_ends_with($name,'Json');
        $body = $verb==='get' ? null : ($args[1] ?? null);
        $headers = $args[$verb==='get' ? 1 : 2] ?? null;
        if (count($args)>($verb==='get' ? 2 : 3)) return null;
        if ($headers!==null) {
            if (!$headers instanceof E\Array_) return null;
            foreach ($headers->items as $item) {
                if (!$item || $item->unpack || !$item->key instanceof S\String_ || $item->key->value==='accept') return null;
            }
        }
        $this->context = true;
        $steps = '';
        if ($actor) {
            [$user,$guard] = self::plainArguments($actor)+[1=>null];
            $steps .= '.acting_as('.$this->borrowed($user).')';
            if ($guard) $steps .= '.guard('.$this->arg($guard).')';
        }
        foreach ($prepares as $prepare) $this->call('context()->'.$prepare->name,$prepare);
        $uri = $this->arg($args[0]);
        if ($json) $steps .= $verb==='get' ? '.header("accept", "application/json")' : '.json('.($body ? 'json_arg!('.$this->value($body).')' : 'json!([])').')';
        elseif ($body) $steps .= '.form(json_arg!('.$this->value($body).'))';
        foreach ($headers?->items ?? [] as $item) $steps .= '.header('.quoteRs($item->key->value).', '.$this->arg($item->value).')';
        $temp = '_result_'.$this->calls++;
        $this->resultHints[$temp] = 'response';
        $this->lines[] = "let $temp = app.$verb($uri)$steps.await;";
        return $temp;
    }

    // $this->jsonApi()->expects('tags')->...->get($uri)
    private function nativeJsonApi(E\MethodCall $x): ?string
    {
        $verb = (string)$x->name;
        $last = self::plainArguments($x);
        if (!in_array($verb,['get','post','put','patch','delete'],true) || !$last || count($last)>2) return null;
        $parts = [];
        for ($base=$x->var;;$base=$base->var) {
            if (!$base instanceof E\MethodCall || !$base->name instanceof Identifier || ($args=self::plainArguments($base))===null) return null;
            $name = (string)$base->name;
            if ($name==='jsonApi') break;
            $count = count($args);
            $fits = match ($name) {
                'expects'=>$count===1,
                'includePaths','sort'=>$count>0,
                'withHeader','sparseFields'=>$count===2,
                default=>isset(self::JSON_API[$name]) && $count===1,
            };
            if (!$fits) return null;
            array_unshift($parts,[$name,$args]);
        }
        if (count($args)>1 || isset($this->activeTraitMethods['jsonApi'])) return null;
        $resource = $args[0] ?? null;
        $actor = null;
        for ($case=$base->var;$case instanceof E\MethodCall;$case=$case->var) {
            if ($actor || !$case->name instanceof Identifier || (string)$case->name!=='actingAs' || isset($this->activeTraitMethods['actingAs']) ||
                !in_array(count($actor=self::plainArguments($case) ?? []),[1,2],true)) return null;
        }
        if (!self::isTestCase($case)) return null;
        $this->context = true;
        $steps = '';
        if ($actor) {
            $steps .= '.acting_as('.$this->borrowed($actor[0]).')';
            if (isset($actor[1])) $steps .= '.guard('.$this->arg($actor[1]).')';
        }
        $type = $resource ? $this->arg($resource) : 'Null';
        foreach ($parts as [$name,$args]) {
            if ($name==='expects') $type = $this->arg($args[0]);
            elseif ($name==='includePaths' || $name==='sort') {
                $literal = !array_filter($args,static fn($arg)=>!$arg instanceof S\String_);
                $list = array_map(fn($arg)=>$literal ? quoteRs($arg->value) : $this->arg($arg),$args);
                $steps .= ($name==='sort' ? '.sort(' : '.include_paths(').($literal ? '[' : 'list![').implode(', ',$list).'])';
            } elseif ($name==='withHeader') $steps .= '.header('.$this->arg($args[0]).', '.$this->arg($args[1]).')';
            elseif ($name==='sparseFields') $steps .= '.sparse_fields('.$this->arg($args[0]).', '.$this->arg($args[1]).')';
            else $steps .= '.'.self::JSON_API[$name].'(json_arg!('.$this->value($args[0]).'))';
        }
        $uri = $this->arg($last[0]);
        // The headers of the request itself replace the others.
        if (isset($last[1])) $steps .= '.headers(json_arg!('.$this->value($last[1]).'))';
        $temp = '_result_'.$this->calls++;
        $this->resultHints[$temp] = 'response';
        $this->lines[] = "let $temp = app.json_api($type)$steps.$verb($uri).await;";
        return $temp;
    }

    private function nativeDatabase(string $method, array $args): bool
    {
        $name = match ($method) {
            'assertDatabaseHas'=>'assert_database_has', 'assertDatabaseMissing'=>'assert_database_missing',
            'assertDatabaseCount'=>'assert_database_count', 'assertDatabaseEmpty'=>'assert_database_empty',
            'assertModelExists'=>'assert_model_exists', 'assertModelMissing'=>'assert_model_missing', default=>null,
        };
        if ($name===null) return false;
        $rows = in_array($method,['assertDatabaseHas','assertDatabaseMissing'],true);
        if ($rows) {
            if (!($args[1] ?? null) instanceof E\Array_) return false;
            foreach ($args[1]->items as $item) if (!$item || !$item->key) return false;
        }
        $connection = $args[$rows || $method==='assertDatabaseCount' ? 2 : 1] ?? null;
        if (str_contains($method,'Model')) $values = $this->borrowed($args[0]);
        else $values = $this->arg($args[0]);
        if ($rows) $values .= ', json_arg!('.$this->value($args[1]).')';
        elseif ($method==='assertDatabaseCount') $values .= ', '.$this->arg($args[1]);
        $on = $connection ? '.connection('.$this->arg($connection).')' : '';
        ++$this->calls;
        $this->lines[] = "app.$name($values)$on.await;";
        ++$this->checks;
        return true;
    }

    // Whether the expression can only be an HTTP response. MCP, Livewire and console
    // tests have methods with the same names.
    private function isResponse($x): bool
    {
        while ($x instanceof E\MethodCall && $x->name instanceof Identifier && str_starts_with((string)$x->name,'assert')) $x = $x->var;
        if ($x instanceof E\Variable && is_string($x->name)) return $this->responseVariables[$x->name] ?? false;
        return $x instanceof E\MethodCall && $x->name instanceof Identifier && isset(self::REQUESTS[(string)$x->name]) &&
            count($x->args)>0 && !($x->var instanceof E\StaticCall);
    }

    // Whether the expression can only be a component under test: Livewire::test(...) and what follows it.
    // A component has methods with the names of a response, a fake and an MCP answer.
    private function isComponent($x): bool
    {
        $tested = false;
        while ($x instanceof E\MethodCall && $x->name instanceof Identifier) {
            $name = (string)$x->name;
            // These give a value, and not the component.
            if (in_array($name,['get','html','id','instance','invade','viewData','getData','dump','dd'],true)) return false;
            // $this->view(...) and the like give one with checks of its own, which are not those of a response.
            if ($this->testingApi && in_array($name,['view','blade','component'],true) && self::isTestCase($x->var)) return true;
            $tested = $tested || $name==='test';
            $x = $x->var;
        }
        $testable = 'Livewire\\Features\\SupportTesting\\Testable';
        // A stored arrow can construct the component, including after actingAs().
        // Follow only a statically rooted test() to avoid recursive callbacks.
        if ($x instanceof E\FuncCall && $x->name instanceof E && ($key=$this->callbackKey($x->name))!==null &&
            ($fn=$this->fixtureReceivers['call:'.$key] ?? null) instanceof E\ArrowFunction &&
            (($body=$fn->expr) instanceof E\StaticCall || ($body instanceof E\MethodCall && $body->var instanceof E\StaticCall)))
            return $this->isComponent($body);
        // The declared type of a parameter or of the function that gives it.
        if ($x instanceof E\Variable && is_string($x->name))
            return ($this->componentVariables[$x->name] ?? false) || ($this->fixtureReceivers['$'.$x->name] ?? null)===$testable;
        if ($x instanceof E\FuncCall && $x->name instanceof Name && ([$helper,$imports]=($this->helpers[(string)$x->name] ?? [null,null])) && $helper) {
            $type = $helper->returnType;
            if (!$type instanceof Name || $type->isSpecialClassName()) return false;
            $parts = $type->getParts();
            if (!$type->isFullyQualified()) $parts[0] = ($imports ?? $this->imports)[strtolower($parts[0])] ?? $parts[0];
            return implode('\\',$parts)===$testable;
        }
        if ($x instanceof E\FuncCall && $x->name instanceof Name && $x->name->isUnqualified())
            return ($this->applicationReturnTypes[(string)$x->name] ?? null)===$testable;
        return $x instanceof E\StaticCall && $x->class instanceof Name && $x->name instanceof Identifier &&
            in_array($this->name($x->class,true),['\\Livewire\\Livewire','\\Livewire\\Volt\\Volt'],true) && ($tested || (string)$x->name==='test');
    }

    private function nativeCheck(E\MethodCall $check, string $response, bool $http): bool
    {
        $method = (string)$check->name;
        $args = self::plainArguments($check);
        if ($args===null) return false;
        $count = count($args);
        $name = strtolower(preg_replace('/(?<=[a-z])(?=[A-Z])/','_',$method));
        // Only Laravel's HTTP responses have the other methods.
        if (!$http && !str_contains($method,'Json') && !in_array($method,['assertCreated','assertForbidden','assertConflict',
            'assertUnprocessable','assertUnauthorized','assertTooManyRequests','assertMethodNotAllowed'],true)) return false;
        foreach ($args as $arg) {
            if ($arg instanceof E\Closure || $arg instanceof E\ArrowFunction || ($arg instanceof E\ClassConstFetch && $method!=='assertStatus') || $arg instanceof E\New_) return false;
        }
        if (isset(self::DOCUMENT_CHECKS[$method])) {
            if ($count!==self::DOCUMENT_CHECKS[$method]) return false;
            $values = array_map(fn($arg)=>$arg instanceof E\Array_ ? 'json_arg!('.$this->value($arg).')' : $this->arg($arg),$args);
        } elseif (in_array($method,self::STATUS_CHECKS,true)) {
            if ($count) return false;
            $values = [];
        } elseif (in_array($method,['assertStatus','assertHeaderMissing','assertJsonMissingPath','assertSee','assertDontSee'],true)) {
            if ($count!==1 || $args[0] instanceof E\Array_ || ($method==='assertHeaderMissing' && !$args[0] instanceof S\String_)) return false;
            $values = [$this->arg($args[0])];
        } elseif ($method==='assertNoContent') {
            if ($count) return false;
            $values = [];
        } elseif ($method==='assertHeader') {
            if (!$args || $count>2 || !$args[0] instanceof S\String_) return false;
            if ($count===1) $name = 'assert_header_present';
            $values = array_map($this->arg(...),$args);
        } elseif ($method==='assertJsonPath') {
            if ($count!==2) return false;
            $values = [$this->arg($args[0]),($args[1] instanceof E\Array_ ? 'json_arg!(' : 'arg!(').$this->value($args[1]).')'];
        } elseif ($method==='assertJsonCount') {
            if ($count!==1 && $count!==2) return false;
            $number = $this->arg($args[0]);
            $values = $count===1 ? [$number] : [$this->arg($args[1]),$number];
            if ($count===2) $name = 'assert_json_count_at';
        } elseif (in_array($method,['assertJson','assertExactJson','assertJsonStructure'],true)) {
            if ($count!==1 || !$args[0] instanceof E\Array_) return false;
            $values = ['json_arg!('.$this->value($args[0]).')'];
        } elseif ($method==='assertJsonValidationErrors') {
            if ($count!==1) return false;
            $fields = $args[0] instanceof E\Array_ ? array_map(static fn($item)=>$item && !$item->key && !$item->unpack ? $item->value : null,$args[0]->items) : $args;
            foreach ($fields as $field) if (!$field instanceof S\String_) return false;
            if (!$fields) return false;
            $name = 'assert_invalid';
            $values = ['&['.implode(', ',array_map(static fn($field)=>quoteRs($field->value),$fields)).']'];
        } else return false;
        $call = ".$name(".implode(', ',$values).')';
        $last = array_key_last($this->lines);
        if ($last!==null && preg_match('/^'.$response.'\.assert_.*;$/Ds',$this->lines[$last])) {
            $this->lines[$last] = substr($this->lines[$last],0,-1).$call.';';
        } else $this->lines[] = $response.$call.';';
        ++$this->checks;
        return true;
    }
}
