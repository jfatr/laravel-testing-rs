<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Name, Identifier};

trait UnitFakes
{
    private function spyCheck(E\StaticCall|E\MethodCall $call, string $target): string
    {
        must(count($call->args) >= 1 && count($call->args) <= 2,$call,'spy method required');
        $result = $this->call('mockTarget($args[0])->'.$call->name,$call,[$target]);
        $this->recordCheck();
        return $result;
    }

    // Only the mailable class and recipient travel from HTTP to the test.
    // Never approximate an arbitrary callback by checking the class alone.
    private function browserRecipient(E\ArrowFunction $matcher, E $subject): E
    {
        $param=$matcher->params[0] ?? null;
        $test=$matcher->expr;
        must(count($matcher->params)===1 && !$matcher->byRef && !$param->byRef && !$param->variadic &&
            !$param->default && $param->var instanceof E\Variable && is_string($param->var->name) &&
            (!$matcher->returnType || ($matcher->returnType instanceof Identifier && (string)$matcher->returnType==='bool')) &&
            $subject instanceof E\ClassConstFetch && $subject->class instanceof Name &&
            $subject->name instanceof Identifier && strtolower((string)$subject->name)==='class' &&
            (!$param->type || ($param->type instanceof Name && $this->name($param->type,true)===$this->name($subject->class,true))) &&
            $test instanceof E\MethodCall && $test->var instanceof E\Variable && $test->var->name===$param->var->name &&
            $test->name instanceof Identifier && (string)$test->name==='hasTo',$matcher,'expected mail recipient matcher');
        [$address]=argsOf($test,1);
        $root=$address instanceof E\PropertyFetch && $address->name instanceof Identifier ? $address->var : $address;
        must($address instanceof PhpParser\Node\Scalar\String_ || ($root instanceof E\Variable &&
            is_string($root->name) && $root->name!==$param->var->name && $root->name!=='this'),
            $address,'expected a captured recipient');
        return $address;
    }

    private function notificationCheck(E\StaticCall $call, string $class, string $method, array $args): void
    {
        $arity = match ($method) {
            'assertSentOnDemand','assertSentOnDemandTimes' => [1,2],
            'assertSentOnDemandOnce','assertCount','assertNothingSentTo' => [1],
            'assertSentTo','assertNotSentTo','assertSentToTimes' => [2,3],
            'assertSentTimes','assertSentToOnce' => [2],
            default => [],
        };
        must(in_array(count($args),$arity,true),$call,'notification assertion');
        $position = $method==='assertSentOnDemand' ? 0 : 1;
        $subject = $args[$position] ?? null;
        if ($subject instanceof E\Closure || $subject instanceof E\ArrowFunction) {
            // Laravel normally infers the notification from the first parameter.
            // Rust callbacks cross the adapter with an untyped PHP wrapper.
            $type = $subject->params[0]->type ?? null;
            must(in_array($method,['assertSentOnDemand','assertSentTo','assertNotSentTo'],true) &&
                count($args)===$position+1 && $type instanceof Name,$subject,'notification matcher type');
            $call = clone $call;
            $name = new E\ClassConstFetch($type,new Identifier('class'));
            array_splice($call->args,$position,0,[new PhpParser\Node\Arg($name)]);
        }
        $target = 'notificationFake('.$class.'::getFacadeRoot())->'.$method;
        $this->call($target,$call);
        $this->recordCheck();
    }

    // Only count methods supplied by Laravel AI itself. A class can replace a
    // trait method, or choose another implementation through an adaptation.
    private function agentAssertion(string $class, string $method): bool
    {
        if (!$this->applicationRoot || !in_array($method,['assertPrompted','assertPromptedTimes','assertNeverPrompted','assertNotPrompted'],true)) return false;
        [$own,$packages]=$this->composer[$this->applicationRoot] ??= self::composerNamespaces($this->applicationRoot);
        $class=ltrim($class,'\\');
        $entry=$this->packageClass($class,$own) ?? $this->packageClass($class,$packages);
        if (!$entry || !$entry[1] instanceof PhpParser\Node\Stmt\Class_ || $entry[1]->getMethod($method)) return false;
        $found=false;
        foreach ($entry[1]->getTraitUses() as $use) {
            if ($use->adaptations) return false;
            foreach ($use->traits as $trait) if ((string)$trait==='Laravel\\Ai\\Promptable') $found=true;
        }
        if ($found) $this->sourceHashes[$class]=$entry[0];
        return $found;
    }

    private function fakeCheck(E\StaticCall $call): void
    {
        $class = $this->name($call->class);
        $method = (string)$call->name;
        $prefix = '\\Illuminate\\Support\\Facades\\';
        // Preserve the framework's own matchers, including request ordering
        // and disk-specific checks that cannot be reduced to a count.
        $methods = match ($class) {
            '\\Filament\\Notifications\\Notification'=>['assertNotified','assertNotNotified'],
            $prefix.'Bus'=>['assertChained','assertDispatchedSync','assertNotDispatchedSync'],
            '\\Workflow\\WorkflowStub'=>['assertDispatched','assertNotDispatched','assertDispatchedTimes','assertNothingDispatched'],
            $prefix.'Log'=>['assertLogged'],
            '\\Illuminate\\Support\\Facades\\Queue'=>['assertPushedOn'],
            '\\Illuminate\\Support\\Facades\\Http'=>['assertSentInOrder'],
            '\\Illuminate\\Support\\Facades\\Storage'=>['assertExists','assertMissing','assertDirectoryEmpty'],
            '\\Illuminate\\Support\\Sleep'=>['assertSlept','assertNeverSlept','assertSleptTimes','assertSequence'],
            '\\Laravel\\Ai\\AnonymousAgent'=>['assertPrompted','assertNeverPrompted','assertNotPrompted'],
            default=>[],
        };
        // BusFake reflects every matcher in a chain to find its job class.
        if ($class===$prefix.'Bus' && $method==='assertChained' &&
            ($chain=$call->args[0]->value ?? null) instanceof E\Array_) {
            $chain=clone $chain;
            foreach ($chain->items as $index=>$item) {
                if (!$item || $item->key || $item->unpack ||
                    !($item->value instanceof E\ArrowFunction || $item->value instanceof E\Closure)) continue;
                $type=$item->value->params[0]->type ?? null;
                must($type instanceof Name,$item->value,'typed job in chain');
                $wrapped=$this->invoke('static fn('.$this->name($type).' $job) => $args[0]($job)',[$this->callback($item->value)]);
                $chain->items[$index]=clone $item;
                $chain->items[$index]->value=new E\Variable('matcher',['rustReceiver'=>$wrapped]);
            }
            $call=clone $call;
            $call->args[0]=clone $call->args[0];
            $call->args[0]->value=$chain;
        }
        if (in_array($class,[$prefix.'Bus',$prefix.'Queue'],true) &&
            in_array($method,['assertDispatchedTimes','assertPushedTimes','assertDispatched','assertPushed'],true) &&
            isset($call->args[0]) && (($first = $call->args[0]->value) instanceof E\Closure || $first instanceof E\ArrowFunction)) {
            $type = $first->params[0]->type ?? null;
            must($type instanceof Name,$first,'typed job matcher');
            $callback = $this->callback($first);
            $wrapped = $this->invoke('static fn('.$this->name($type).' $job) => $args[0]($job)',[$callback]);
            $tail = clone $call;
            array_shift($tail->args);
            // call() only emits arguments present in the AST. Keep the typed matcher first.
            $tail->args = [new PhpParser\Node\Arg(new E\Variable('matcher',['rustReceiver'=>$wrapped])),...$tail->args];
            $this->call($class.'::'.$method,$tail);
            $this->recordCheck();
            return;
        }
        if (in_array($method,$methods,true) || $this->agentAssertion($class,$method)) {
            must(!$this->browser?->visited(),$call,'unrecorded browser fake assertion');
            $this->call($class.'::'.$method,$call);
            $this->recordCheck();
            return;
        }
        must(str_starts_with($class,$prefix),$call,'test helper');
        $facade = substr($class,strlen($prefix));
        $args = argsOf($call,count($call->args));
        $browser = $this->browser?->visited();
        if ($browser && $facade==='Http' && $this->browser->hasFake('Http') &&
            (($method==='assertNothingSent' && !$args) || ($method==='assertSentCount' && count($args)===1 &&
                $args[0] instanceof PhpParser\Node\Scalar\Int_))) {
            $want=$args ? $args[0]->value : 0;
            $local=$this->invoke($class.'::recorded()->count()',[]);
            $this->lines[]='let Int(_requests) = '.$local.' else { return Err("invalid HTTP count".into()); };';
            $this->lines[]='assert_eq!(_requests + i64::try_from(browser.php_http_total())?, '.$want.
                ', "'.$method.' at PHP line '.$call->getStartLine().'");';
            $this->recordCheck();
            return;
        }
        // One matching request from the local queue worker is sufficient
        // evidence for assertSent. Absence, exact totals and ordering cannot
        // be inferred from this process alone.
        if ($browser && $facade==='Http' && $method==='assertSent' &&
            ($this->browser->pollsFixture || $this->browser->hasFake('Http'))) {
            $browser=false;
        }
        if ($browser && $facade==='Notification' && $method==='assertSentTo' && count($args)===2 &&
            $this->browser->hasFake('Notification') && $args[1] instanceof E\ClassConstFetch &&
            $args[1]->name instanceof Identifier && (string)$args[1]->name==='class') {
            $this->invoke('browserAssertSentTo($args[0], $args[1])',array_map($this->value(...),$args));
            $this->recordCheck();
            return;
        }
        if ($browser && $facade==='Mail' && !$args && $this->browser->hasFake('Mail') &&
            in_array($method,['assertNothingQueued','assertNothingSent'],true)) {
            $this->call($class.'::'.$method,$call);
            $queued=$method==='assertNothingQueued' ? 'true' : 'false';
            $this->lines[]='assert_eq!(browser.php_mail_total('.$queued.'), 0, "'.$method.' at PHP line '.$call->getStartLine().'");';
            $this->recordCheck();
            return;
        }
        if ($browser) {
            // HTTP requests have their own Laravel container. Only the counts
            // captured by the isolated bridge can be combined with CLI state.
            must(in_array($facade,['Mail','Queue','Bus'],true) && $this->browser->hasFake($facade) &&
                preg_match('/^assert(?:Not)?(?:Sent|Queued|Pushed|Dispatched)(?:Once|Times)?$/D',$method),
                $call,'unrecorded browser fake assertion');
        }
        if ($facade==='Process' && in_array($method,[
            'assertRan','assertRanTimes','assertRanInOrder','assertDidntRun','assertNotRan','assertNothingRan',
        ],true)) {
            $this->call($class.'::'.$method,$call);
            $this->recordCheck();
            return;
        }
        if ($facade==='Exceptions' && in_array($method,[
            'assertReported','assertNotReported','assertReportedCount','assertNothingReported',
        ],true)) {
            $predicate = $args[0] ?? null;
            if ($predicate instanceof E\Closure || $predicate instanceof E\ArrowFunction) {
                $type = $predicate->params[0]->type ?? null;
                must(count($args)===1 && $type instanceof Name && count($predicate->params)===1 &&
                    in_array($method,['assertReported','assertNotReported'],true),$call,'exception predicate');
                // Laravel infers the expected class from the callback signature.
                $signature = $this->name($type,true);
                $this->invoke($class.'::'.$method.'(static fn('.$signature.' $e) => $args[0]($e))',
                    [$this->value($predicate)]);
            } else $this->call($class.'::'.$method,$call);
            $this->recordCheck();
            return;
        }
        if (!$args && in_array([$facade,$method],[
            ['Bus','assertNothingDispatched'],['Bus','assertNothingBatched'],
            ['Mail','assertNothingSent'],['Mail','assertNothingQueued'],['Event','assertNothingDispatched'],
        ],true)) {
            // Let Laravel inspect all dispatch modes and its private fake state.
            $this->call($class.'::'.$method,$call);
            $this->recordCheck();
            return;
        }
        if ($facade==='Bus' && $method==='assertBatched') {
            must(count($args)===1 && ($args[0] instanceof E\Closure || $args[0] instanceof E\ArrowFunction ||
                $args[0] instanceof E\Array_),$call,'batch matcher');
            $this->call($class.'::'.$method,$call);
            $this->recordCheck();
            return;
        }
        if (count($args)===1 && in_array([$facade,$method],[
            ['Bus','assertBatchCount'],['Mail','assertQueuedCount'],['Mail','assertSentCount'],
            ['Mail','assertOutgoingCount'],['Queue','assertCount'],
        ],true)) {
            $this->call($class.'::'.$method,$call);
            $this->recordCheck();
            return;
        }
        if ($facade==='Notification' && $method!=='assertNothingSent') {
            $this->notificationCheck($call,$class,$method,$args);
            return;
        }
        $want = null;
        $values = [];
        if ($facade==='Http') {
            if ($method==='assertNothingSent' && !$args) $want = 'Int(0)';
            elseif ($method==='assertSentCount' && count($args)===1) $want = $this->value($args[0]);
            else {
                // Laravel's single-argument matcher ignores surplus literal arguments.
                if ($method==='assertSent' && count($args)===2 && $args[1] instanceof PhpParser\Node\Scalar\Int_) {
                    $this->call($class.'::'.$method,$call);
                    $this->recordCheck();
                    return;
                }
                must(in_array($method,['assertSent','assertNotSent'],true) && count($args)===1 &&
                    ($args[0] instanceof E\Closure || $args[0] instanceof E\ArrowFunction ||
                    $args[0] instanceof E\Variable || $args[0] instanceof E\PropertyFetch || ($args[0] instanceof E\FuncCall && $args[0]->isFirstClassCallable())),$call,'HTTP fake assertion');
                $values[] = $this->value($args[0]);
                if ($method==='assertNotSent') $want = 'Int(0)';
            }
            $read = 'recorded('.($values?'$args[0]':'').')->count()';
        } elseif ($facade==='Mail' && $method==='assertNothingOutgoing' && !$args) {
            $this->invoke($class.'::assertNothingOutgoing()',[]);
            $this->recordCheck(2);
            return;
        } elseif (!$args && in_array([$facade,$method],[
            ['Queue','assertNothingPushed'],['Notification','assertNothingSent'],
        ],true)) {
            $read = $facade==='Queue' ? 'pushedJobs()' : 'sentNotifications()';
            $want = 'Array(vec![])';
        } else {
            must(in_array($facade,['Queue','Bus','Event','Mail'],true),$call,'test helper');
            $action = match ($facade) {
                'Queue'=>'Pushed', 'Mail'=>str_contains($method,'Queued') ? 'Queued':'Sent', default=>'Dispatched',
            };
            $base = 'assert'.$action;
            must(count($args)>=1 && count($args)<=2 && ($args[0] instanceof E\ClassConstFetch ||
                $args[0] instanceof PhpParser\Node\Scalar\String_ ||
                ($facade==='Event' && $args[0] instanceof E\BinaryOp\Concat && $this->constantValue($args[0]))),$call,'fake subject');
            // A typed dataset parameter can be reassigned to a callback.
            if (!$browser && $this->testingApi && $method===$base && ($args[1] ?? null) instanceof E\Variable) {
                $this->call($class.'::'.$method,$call);
                $this->recordCheck();
                return;
            }
            $values[] = $this->value($args[0]);
            if ($method===$base.'Once' && count($args)===1) $want = 'Int(1)';
            elseif ($method===$base.'Times') $want = isset($args[1]) ? $this->value($args[1]) : 'Int(1)';
            elseif ($method===$base && (($args[1] ?? null) instanceof PhpParser\Node\Scalar\Int_ || ($args[1] ?? null) instanceof E\ClassConstFetch ||
                (($args[1] ?? null) instanceof E\BinaryOp\Plus && $this->constantValue($args[1])))) {
                $want = $this->value($args[1]);
            } elseif ($method===$base && ($args[1] ?? null) instanceof E\Ternary && $args[1]->if instanceof PhpParser\Node\Scalar\Int_ &&
                $args[1]->else instanceof PhpParser\Node\Scalar\Int_) {
                $want = $this->value($args[1]);
            } else {
                must($method===$base || $method==='assertNot'.$action,$call,'fake assertion');
                if ($method!==$base) $want = 'Int(0)';
                if (isset($args[1])) {
                    must($args[1] instanceof E\Closure || $args[1] instanceof E\ArrowFunction || $args[1] instanceof E\Variable,$call,'fake matcher');
                    if ($browser && $facade==='Mail' && $method===$base && $args[1] instanceof E\ArrowFunction) {
                        $recipient=$this->value($this->browserRecipient($args[1],$args[0]));
                    } else {
                        $matcher=$this->value($args[1]);
                        $values[]=$args[1] instanceof E\Variable ? $this->invoke('asClosure($args[0])',[$matcher]) : $matcher;
                    }
                }
            }
            $params = count($values)===2 ? '$args[0],$args[1]' : '$args[0]';
            $read = lcfirst($action).'('.$params.')->count()';
            if ($facade==='Bus') {
                // Presence checks short-circuit, while exact counts include all modes.
                $op = count($values)===2 ? ' || ' : ' + ';
                $read = implode($op,array_map(fn($suffix)=>$class.'::dispatched'.$suffix.'('.$params.')->count()',
                    ['','AfterResponse','Sync']));
                $read = '('.$read.')';
                if (count($values)===2) $read = '(int)'.$read;
            }
        }
        if ($browser) {
            must(count($values)===1,$call,'browser fake matcher');
            $this->lines[] = 'let _subject = '.$values[0].';';
            $values[0] = '_subject.clone()';
        }
        if (isset($recipient)) {
            $this->lines[]='let _recipient = '.$recipient.';';
            $values[]='_recipient.clone()';
            $read=lcfirst($action).'($args[0], static fn ($mail) => $mail->hasTo($args[1]))->count()';
        }
        $actual = $this->invoke($facade==='Bus' ? $read : $class.'::'.$read,$values);
        if ($browser) {
            $count = match ($action) {
                'Sent'=>'php_mail_count(_class, false)',
                'Queued'=>'php_mail_count(_class, true)',
                'Pushed'=>'php_pushed_count(_class)',
                'Dispatched'=>'php_bus_count(_class)',
            };
            $this->lines[] = 'let (Text(_class), Int(_local)) = (_subject, '.$actual.') else { return Err("invalid fake count".into()); };';
            $this->lines[] = 'let _class = std::str::from_utf8(&_class)?;';
            if (isset($recipient)) {
                $this->lines[]='let Text(_address) = _recipient else { return Err("expected mail address".into()); };';
                $count='php_mail_recipient_count(_class, std::str::from_utf8(&_address)?, '.($action==='Queued'?'true':'false').')';
            }
            $actual = 'Int(_local + i64::try_from(browser.'.$count.')?)';
        }
        $test = $want===null ? 'assert!(matches!('.$actual.', Int(1..))' : 'assert_eq!('.$actual.', '.$want;
        $this->lines[] = $test.', "'.$method.' at PHP line '.$call->getStartLine().'");';
        $this->recordCheck();
    }
}
