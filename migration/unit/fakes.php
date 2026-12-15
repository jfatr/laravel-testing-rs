<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Name, Identifier};

trait UnitFakes
{
    private function fakeCheck(E\StaticCall $call): void
    {
        $class = $this->name($call->class);
        $method = (string)$call->name;
        $prefix = '\\Illuminate\\Support\\Facades\\';
        must(str_starts_with($class,$prefix),$call,'test helper');
        $facade = substr($class,strlen($prefix));
        $args = argsOf($call,count($call->args));
        $want = null;
        $values = [];
        if ($facade==='Http') {
            if ($method==='assertNothingSent' && !$args) $want = 'Int(0)';
            elseif ($method==='assertSentCount' && count($args)===1) $want = $this->value($args[0]);
            else {
                must(in_array($method,['assertSent','assertNotSent'],true) && count($args)===1 &&
                    ($args[0] instanceof E\Closure || $args[0] instanceof E\ArrowFunction),$call,'HTTP fake assertion');
                $values[] = $this->value($args[0]);
                if ($method==='assertNotSent') $want = 'Int(0)';
            }
            $read = 'recorded('.($values?'$args[0]':'').')->count()';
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
                $args[0] instanceof PhpParser\Node\Scalar\String_),$call,'fake subject');
            $values[] = $this->value($args[0]);
            if ($method===$base.'Once' && count($args)===1) $want = 'Int(1)';
            elseif ($method===$base.'Times') $want = isset($args[1]) ? $this->value($args[1]) : 'Int(1)';
            elseif ($method===$base && ($args[1] ?? null) instanceof PhpParser\Node\Scalar\Int_) {
                $want = $this->value($args[1]);
            } else {
                must($method===$base || $method==='assertNot'.$action,$call,'fake assertion');
                if ($method!==$base) $want = 'Int(0)';
                if (isset($args[1])) {
                    must($args[1] instanceof E\Closure || $args[1] instanceof E\ArrowFunction,$call,'fake matcher');
                    $values[] = $this->value($args[1]);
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
