<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier};

// A static helper can record object URLs around a single page action.
// Read the helper from the same hashed source set as the Page Object.
trait BrowserBlobReads
{
    private function blobMethod(T\Class_ $class, string $name, int $arity, string $result): T\ClassMethod
    {
        $method=$class->getMethod($name);
        must($method && $method->isPublic() && $method->isStatic() && !$method->byRef &&
            $method->returnType instanceof Identifier && (string)$method->returnType===$result &&
            count($method->params)===$arity && $method->stmts,$class,'expected static blob helper');
        foreach ($method->params as $i=>$param) {
            must(!$param->byRef && !$param->variadic && $param->var instanceof E\Variable &&
                is_string($param->var->name) && (!$i || ($param->type instanceof Identifier &&
                    (string)$param->type===($i===1 ? 'string' : 'float'))),$param,'invalid blob parameter');
        }
        return $method;
    }

    private function blobRead(array $body, array $object, T\Class_ $class, array $params): E\MethodCall
    {
        [$record,$action,$result]=$body;
        $start=$record->expr;
        $end=$result->expr;
        must($start->class instanceof Name && $end->class instanceof Name &&
            $this->name($start->class)===$this->name($end->class) &&
            $start->name instanceof Identifier && (string)$start->name==='startRecording' &&
            $end->name instanceof Identifier && (string)$end->name==='waitForFile' &&
            $action instanceof T\Expression && $action->expr instanceof E\MethodCall,
            $result,'expected paired blob recorder');
        $helper=$this->classes[$this->name($start->class)] ?? null;
        must($helper && $helper->isFinal() && !$helper->extends && !$helper->getTraitUses(),
            $start,'missing blob recorder source');
        [$target]=argsOf($start,1);
        [$page,$mime]=argsOf($end,2);
        must($this->onField(new E\MethodCall($target,'script'),$object[1],'script') &&
            fingerprint($target)===fingerprint($page),$start,'expected same blob page');
        $begin=$this->blobMethod($helper,'startRecording',1,'void');
        $install=$begin->stmts[0]->expr ?? null;
        must(count($begin->stmts)===1 && $begin->stmts[0] instanceof T\Expression &&
            $install instanceof E\MethodCall && $install->var instanceof E\Variable &&
            $install->var->name===$begin->params[0]->var->name && $install->name instanceof Identifier &&
            (string)$install->name==='script',$begin,'expected blob setup script');
        [$setup]=argsOf($install,1);
        must($setup instanceof S\String_,$setup,'expected literal recording script');
        $chain=[];
        $root=$action->expr;
        while ($root instanceof E\MethodCall && $root->name instanceof Identifier) {
            array_unshift($chain,$this->boundCall($root,$class,$params));
            $root=$root->var;
        }
        must($chain && $root instanceof E\Variable && $root->name==='this',$action,'expected local download action');
        $steps=$this->expand($object,$chain,false,1,$class);
        $install=clone $install;
        $install->var=$target;
        array_unshift($steps,$install);
        $wait=$this->blobMethod($helper,'waitForFile',3,'string');
        [$source,$timeout,$delay]=$this->blobPoll($wait,$helper,$this->literal($mime,$class,$params),$target);
        $read=clone $install;
        $read->setAttribute('blobRead',[$steps,$source,$timeout,$delay]);
        return $read;
    }

    private function blobPoll(T\ClassMethod $method, T\Class_ $class, E $media, E $target): array
    {
        global $parser,$pp;
        $body=$method->stmts;
        must(count($body)===4 && $body[1] instanceof T\Expression && $body[2] instanceof T\While_ &&
            count($body[2]->stmts)===3,$method,'expected bounded blob poll');
        [$encode,$init,$loop,$failure]=$body;
        [$read,$guard,$pause]=$loop->stmts;
        [$page,$mime,$seconds]=$method->params;
        $params=[$mime->var->name=>$media,$seconds->var->name=>$seconds->default];
        must($seconds->default instanceof S\Float_ && $media instanceof S\String_ &&
            $page->var->name==='page' && $mime->var->name==='mediaType' && $seconds->var->name==='seconds',
            $method,'expected blob arguments');
        $this->encodedArgument($encode,$class,$params);
        $script=$read->expr->expr ?? null;
        $wait=$pause->expr ?? null;
        must($read instanceof T\Expression && $read->expr instanceof E\Assign &&
            $read->expr->var instanceof E\Variable && $read->expr->var->name==='recordedBase64' &&
            $script instanceof E\MethodCall && $script->var instanceof E\Variable && $script->var->name==='page' &&
            $script->name instanceof Identifier && (string)$script->name==='script' &&
            $pause instanceof T\Expression && $wait instanceof E\MethodCall &&
            $wait->var instanceof E\Variable && $wait->var->name==='page' &&
            $init->expr instanceof E\Assign && $init->expr->var instanceof E\Variable &&
            !in_array($init->expr->var->name,['page','recordedBase64','recordedBytes'],true),
            $loop,'expected blob observation and pause');
        [$source]=argsOf($script,1);
        $source=$this->literal($source,$class,$params);
        $wait=clone $wait;
        $wait->var=$target;
        [$timeout,$delay]=$this->pauseTiming($init,$loop->cond,new T\Expression($wait),
            (string)$target->name,$class,$params);
        $this->scriptTimeout($failure,$params,$class);
        // Compare executable statements, allowing the project's own
        // diagnostic text. Reject extra statements or permissive decoding.
        $reject=$guard->stmts[1]->stmts[0] ?? null;
        must($reject instanceof T\Expression,$guard,'missing blob decoding guard');
        $this->scriptTimeout($reject,$params,$class);
        $pattern=$parser->parse(<<<'CODE'
            <?php
            if (is_string($recordedBase64) && $recordedBase64 !== '') {
                $recordedBytes=base64_decode($recordedBase64,true);
                if ($recordedBytes===false) { throw new RuntimeException('invalid'); }
                return $recordedBytes;
            }
            CODE);
        $pattern[0]->stmts[1]->stmts[0]=$reject;
        must($pp->prettyPrint([$guard])===$pp->prettyPrint($pattern),$guard,'expected strict blob decoding');
        return [$source,$timeout,$delay];
    }
}
