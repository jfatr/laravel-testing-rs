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

    private function fakeCheck(E\StaticCall $call): void
    {
        $class = $this->name($call->class);
        $method = (string)$call->name;
        $prefix = '\\Illuminate\\Support\\Facades\\';
        // Preserve the framework's own matchers, including request ordering
        // and disk-specific checks that cannot be reduced to a count.
        $methods = match ($class) {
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
        // BusFake reflects the first matcher in a chain to find the job class.
        if ($class===$prefix.'Bus' && $method==='assertChained' &&
            ($chain=$call->args[0]->value ?? null) instanceof E\Array_ &&
            ($item=$chain->items[0] ?? null) && !$item->key && !$item->unpack &&
            ($item->value instanceof E\ArrowFunction || $item->value instanceof E\Closure)) {
            $type=$item->value->params[0]->type ?? null;
            must($type instanceof Name,$item->value,'typed first job in chain');
            $callback=$this->callback($item->value);
            $wrapped=$this->invoke('static fn('.$this->name($type).' $job) => $args[0]($job)',[$callback]);
            $call=clone $call;
            $call->args[0]=clone $call->args[0];
            $call->args[0]->value=$chain=clone $chain;
            $chain->items[0]=clone $item;
            $chain->items[0]->value=new E\Variable('matcher',['rustReceiver'=>$wrapped]);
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
        if (in_array($method,$methods,true)) {
            $this->call($class.'::'.$method,$call);
            $this->recordCheck();
            return;
        }
        must(str_starts_with($class,$prefix),$call,'test helper');
        $facade = substr($class,strlen($prefix));
        $args = argsOf($call,count($call->args));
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
            $values[] = $this->value($args[0]);
            if ($method===$base.'Once' && count($args)===1) $want = 'Int(1)';
            elseif ($method===$base.'Times') $want = isset($args[1]) ? $this->value($args[1]) : 'Int(1)';
            elseif ($method===$base && (($args[1] ?? null) instanceof PhpParser\Node\Scalar\Int_ || ($args[1] ?? null) instanceof E\ClassConstFetch ||
                (($args[1] ?? null) instanceof E\BinaryOp\Plus && $this->constantValue($args[1])))) {
                $want = $this->value($args[1]);
            } else {
                must($method===$base || $method==='assertNot'.$action,$call,'fake assertion');
                if ($method!==$base) $want = 'Int(0)';
                if (isset($args[1])) {
                    must($args[1] instanceof E\Closure || $args[1] instanceof E\ArrowFunction || $args[1] instanceof E\Variable,$call,'fake matcher');
                    $matcher=$this->value($args[1]);
                    $values[]=$args[1] instanceof E\Variable ? $this->invoke('asClosure($args[0])',[$matcher]) : $matcher;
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
        $actual = $this->invoke($facade==='Bus' ? $read : $class.'::'.$read,$values);
        $test = $want===null ? 'assert!(matches!('.$actual.', Int(1..))' : 'assert_eq!('.$actual.', '.$want;
        $this->lines[] = $test.', "'.$method.' at PHP line '.$call->getStartLine().'");';
        $this->recordCheck();
    }
}
