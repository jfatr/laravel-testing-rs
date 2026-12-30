<?php
declare(strict_types=1);

// A helper of the project that ten files of tests call was written, and compiled, ten times. Here the functions of
// Rust that several files have are written once, in project.rs, and each file calls that one: `project::click_test_id`.
//
// A file names the classes, methods and functions of PHP that it uses at its start, each in its own way. Those of the
// shared functions are joined at the start of project.rs, where two that differ get different names.
require_once __DIR__.'/rows.php';

final class ProjectModule
{
    private const FUNCTION='/^#\[allow\(unused_labels, unused_variables\)\]\n(?:async )?fn (project_\w+)\(([^\n]*)\) -> Result<Value> \{\n(.*?\n    Ok\([^\n]*\)\n)\}\n/ms';
    private const ITEM='/(const )?((?:r#)?\w+)(?:\(([^()]*)\)(?: = "([^"]*)")?)?/';
    private const KEYWORDS=['as','async','await','break','const','continue','crate','dyn','else','enum','extern','false','fn','for','if','impl','in','let','loop','match','mod','move','mut','pub','ref',
        'return','self','static','struct','super','trait','true','type','unsafe','use','where','while','abstract','become','box','do','final','gen','macro','override','priv','try','typeof','unsized','virtual','yield'];
    // By a number: [the kind, the name in PHP, its parameters], and each name that a file gave it with how often.
    private array $items=[];
    private array $named=[];
    // The name in Rust => the last segment of two classes that differ.
    private array $doubtful=[];

    // The code of each file => [the files, project.rs]
    public static function of(array $codes): array
    {
        return (new self)->share($codes);
    }

    private function share(array $codes): array
    {
        $files=$classes=[];
        foreach ($codes as $path=>$code) if (str_contains($code,"fn project_") && ($file=$this->read($code))) {
            $files[$path]=$file;
            foreach ($file['uses'] as $short=>$class) $classes[$short][$class]=true;
        }
        $this->doubtful=array_filter($classes,static fn($all)=>count($all)>1);
        $all=[];
        foreach ($files as $path=>$file) foreach ($file['functions'] as $name=>$function) if ($key=$this->key($files[$path],$name)) $all[$key][$path]=$name;
        $shared=array_filter($all,static fn($uses)=>count($uses)>1);
        if (!$shared) return [$codes,''];
        // One that a shared one calls is in every file that has the other, so it is shared as well.
        $words=$uses=$imports=$bodies=[];
        foreach ($shared as $key=>$places) {
            $file=$files[array_key_first($places)];
            $function=$file['functions'][current($places)];
            $bodies[$key]=[$file,$function];
            foreach ($function['found'] as [,,$id]) if (is_int($id)) $uses[$id]=($uses[$id] ?? 0)+1;
            preg_match_all('/(?<![\w.:])\w+/',$function['blank'],$found);
            $words+=array_flip($found[0]);
            foreach ($file['uses'] as $short=>$class) if (preg_match("/\b$short\b/",$function['code'])) $imports[$class]=true;
        }
        $names=$this->names($uses,$words);
        $functions=$this->functionNames($shared,$files,$words+array_flip($names));
        $module='';
        // By name: a new helper is one more function, and the others stay where they are.
        asort($functions,SORT_STRING);
        foreach ($functions as $key=>$name) {
            [$file,$function]=$bodies[$key];
            $code=$this->put($function,static fn($id)=>is_int($id) ? $names[$id] : $functions[$file['functions'][$id]['key']]);
            $module.=preg_replace('/^(#[^\n]*\n)((?:async )?fn )\w+/','$1pub(crate) ${2}'.$name,$code);
        }
        foreach ($files as $path=>$file) {
            $moved=[];
            foreach ($file['functions'] as $name=>$function) if (isset($functions[$function['key'] ?? ''])) $moved[$name]=$functions[$function['key']];
            if ($moved) $codes[$path]=$this->without($file,$moved);
        }
        ksort($imports,SORT_STRING|SORT_FLAG_CASE);
        return [$codes,$this->header($names).($imports ? "php_use! {\n".implode('',array_map(static fn($class)=>"    $class;\n",array_keys($imports)))."}\n" : '')."\n".$module];
    }

    // The parts of a file, or null when it has something else at its start.
    private function read(string $code): ?array
    {
        if (!preg_match('/\A((?:\/\/[^\n]*\n)*)strict_types!\(\);\n((?:(?:classes|methods|functions|php_use)! \{\n(?:    [^\n]*\n)*\}\n|use enums::\{[^{}]*\};\n)*)(.*)\z/s',$code,$parts)) return null;
        $file=['top'=>$parts[1]."strict_types!();\n",'names'=>['class'=>[],'method'=>[],'function'=>[],'enum'=>[]],'uses'=>[],'blocks'=>[]];
        preg_match_all('/^(?:(\w+)! \{\n((?:    [^\n]*\n)*)\}|use enums::\{([^{}]*)\};)\n/m',$parts[2],$blocks,PREG_SET_ORDER);
        foreach ($blocks as $block) {
            $lines=array_filter(explode("\n",$block[2]));
            $file['blocks'][]=[$block[1],$lines,$block[0]];
            if ($block[1]==='') {
                foreach (array_map(trim(...),explode(',',$block[3])) as $enum) if ($enum!=='') $file['names']['enum'][$enum]=[$this->item('enum',$enum,'',$enum),[]];
            } elseif ($block[1]==='php_use') {
                foreach ($lines as $line) {
                    $class=trim($line,' ;');
                    $file['uses'][self::last($class)]=$class;
                }
            } elseif ($block[1]==='classes') {
                foreach ($lines as $line) {
                    if (!preg_match('/^    ([\w:]+)(?: as (\w+))? \{(.*)\}$/',$line,$class)) return null;
                    $alias=$class[2] ?: self::last($class[1]);
                    $items=[];
                    foreach ($this->declared($class[3]) ?? [] as $name=>$item) $items[$name]=$this->item('of '.$class[1],...$item);
                    $file['names']['class'][$alias]=[$this->item('class',$class[1],'',$alias),$items];
                }
            } else {
                $kind=$block[1]==='methods' ? 'method' : 'function';
                foreach ($this->declared(implode(' ',array_map(trim(...),$lines)),$kind==='function') as $name=>$item) $file['names'][$kind][$name]=[$this->item($kind,...$item),[]];
            }
        }
        $file['functions']=[];
        $file['rest']=preg_replace_callback(self::FUNCTION,static function ($found) use (&$file): string {
            $file['functions'][$found[1]]=['code'=>$found[0]];
            return "\x01$found[1]\x02";
        },$parts[3]);
        foreach ($file['functions'] as &$function) $function+=$this->find($file,$function['code']);
        return $file;
    }

    // `create(value); create_with() = "create";` by the name in Rust: [the name in PHP, its parameters, the name in Rust].
    private function declared(string $list, bool $isFunction=false): array
    {
        $found=[];
        // A list of constants has commas.
        $list=preg_replace_callback('/\bconst ([^;()]*);/',static fn($one)=>implode('',array_map(static fn($name)=>'const '.trim($name).';',explode(',',$one[1]))),$list);
        preg_match_all(self::ITEM,$list,$items,PREG_SET_ORDER);
        foreach ($items as $item) {
            if ($item[1]!=='') {
                $found[$item[2]]=['const '.$item[2],'',$item[2]];
                continue;
            }
            $values=[];
            foreach (array_filter(array_map(trim(...),explode(',',$item[3] ?? ''))) as $at=>$value) $values[]=($at ? 'value_'.($at+1) : 'value').(preg_match('/: "[^"]*"$/',$value,$named) ? $named[0] : '');
            $found[$item[2]]=[$item[4] ?? ($isFunction ? preg_replace('/^r#/','',$item[2]) : self::camel($item[2])),implode(', ',$values),$item[2]];
        }
        return $found;
    }

    private function item(string $kind, string $php, string $parameters, string $name): int
    {
        $id=$this->items["$kind\0$php\0$parameters"] ??= count($this->items);
        $this->named[$id][$name]=($this->named[$id][$name] ?? 0)+1;
        return $id;
    }

    // Where this code names something of the start of its file: [from, length, its number or the function of the project].
    private function find(array $file, string $code): array
    {
        $blank=preg_replace_callback(RUST_TEXT,static fn($found)=>preg_replace('/[^\n]/',' ',$found[0]),$code);
        preg_match_all('/(?<!\')\b(?:r#)?[A-Za-z_]\w*/',$blank,$words,PREG_OFFSET_CAPTURE);
        $found=[];
        $names=$file['names'];
        $class=null;
        foreach ($words[0] as [$word,$at]) {
            $before=rtrim(substr($blank,max(0,$at-40),min($at,40)));
            $of=$class;
            $class=null;
            if (str_ends_with($before,'::')) {
                if ($of && isset($names['class'][$of][1][$word])) $found[]=[$at,strlen($word),$names['class'][$of][1][$word]];
            } elseif (str_ends_with($before,'.') && !str_ends_with($before,'..')) {
                // The checks are a cell of Rust.
                if (isset($names['method'][$word]) && !str_ends_with($before,'_checks.')) $found[]=[$at,strlen($word),$names['method'][$word][0]];
            } elseif (isset($names['class'][$word])) {
                $found[]=[$at,strlen($word),$names['class'][$word][0]];
                $class=$word;
            } elseif (isset($names['enum'][$word])) $found[]=[$at,strlen($word),$names['enum'][$word][0]];
            elseif (isset($names['function'][$word]) && ($blank[$at+strlen($word)] ?? '')==='(') $found[]=[$at,strlen($word),$names['function'][$word][0]];
            elseif (isset($file['functions'][$word]) && !str_ends_with($before,'fn')) $found[]=[$at,strlen($word),$word];
        }
        return ['found'=>$found,'blank'=>$blank];
    }

    // The same for two functions that do the same, or null for one that stays in its file.
    private function key(array &$file, string $name): ?string
    {
        $function=&$file['functions'][$name];
        if (array_key_exists('key',$function)) return $function['key'];
        $function['key']=null;
        // The files don't agree on what this name is, and the steps read it as PHP does.
        foreach ($this->doubtful as $short=>$_) if (isset($file['uses'][$short]) && preg_match("/\b$short\b/",$function['code'])) return null;
        $isAlone=false;
        $code=$this->put($function,function ($id) use (&$file,&$isAlone,$name): string {
            if (is_int($id)) return "\x03$id\x04";
            if ($id===$name) return "\x05itself\x04";
            $key=$this->key($file,$id);
            $isAlone=$isAlone || $key===null;
            return "\x05$key\x04";
        });
        return $function['key']=$isAlone ? null : hash('sha256',preg_replace('/\bfn \w+/','fn',$code,1));
    }

    private function put(array $function, Closure $name): string
    {
        $code='';
        $end=0;
        foreach ($function['found'] as [$at,$length,$id]) {
            $code.=substr($function['code'],$end,$at-$end).$name($id);
            $end=$at+$length;
        }
        return $code.substr($function['code'],$end);
    }

    // The name in project.rs of each item that its functions use: the one that most files gave it, if no other has it.
    private function names(array $uses, array $words): array
    {
        $about=array_map(static fn($key)=>explode("\0",$key),array_flip($this->items));
        $order=['enum'=>0,'class'=>1,'function'=>2];
        uksort($uses,static fn($a,$b)=>[$order[$about[$a][0]] ?? 3,-$uses[$a],$about[$a]]<=>[$order[$about[$b][0]] ?? 3,-$uses[$b],$about[$b]]);
        $names=$taken=[];
        foreach ($uses as $id=>$_) {
            [$kind,$php]=$about[$id];
            // A function, a class and an enum are names of the module. Each class has its own, and so do the methods.
            $space=in_array($kind,['enum','class','function'],true) ? '' : $kind;
            $options=$this->named[$id];
            uksort($options,static fn($a,$b)=>[-$options[$a],$a]<=>[-$options[$b],$b]);
            $name=array_key_first($options);
            $isFree=static fn(string $name): bool=>!isset($taken[$space][$name]);
            if (!$isFree($name)) {
                $parts=explode('::',$php);
                $base=$kind==='class' ? ($parts[count($parts)-2] ?? 'Php').end($parts) : preg_replace('/_with(?:_\d+)?$/','',$name).'_with';
                for ($name=$base,$i=2;!$isFree($name) || isset($words[$name]) && $kind!=='method';++$i) $name=$base.'_'.$i;
            }
            $taken[$space][$name]=true;
            $names[$id]=$name;
        }
        return $names;
    }

    // `click_test_id` for `clickTestId()`, by the key of its function.
    private function functionNames(array $shared, array $files, array $taken): array
    {
        static $runtime=null;
        // A macro of the steps can name any function of them.
        if ($runtime===null) {
            $runtime=array_flip(self::KEYWORDS);
            foreach ([...glob(__DIR__.'/unit/*.rs'),...glob(__DIR__.'/browser*.rs')] as $path) {
                preg_match_all('/\b(?:fn|mod|static|macro_rules!) (\w+)/',file_get_contents($path),$found);
                $runtime+=array_flip($found[1]);
            }
        }
        $names=[];
        // The order doesn't depend on which file comes first.
        ksort($shared,SORT_STRING);
        foreach ($shared as $key=>$places) {
            $written=$files[array_key_first($places)]['functions'][current($places)]['code'];
            $base=self::isNamed($written) ?? 'part';
            if (isset($runtime[$base]) || isset($taken[$base]) && !isset($names[$base])) $base.='_of_project';
            for ($name=$base,$i=2;isset($names[$name]) || isset($taken[$name]) || isset($runtime[$name]);++$i) $name=$base.'_'.$i;
            $names[$name]=$key;
        }
        return array_flip($names);
    }

    // The name in Rust of the method that a block of ownBody() begins with.
    public static function isNamed(string $code): ?string
    {
        return preg_match('/\blet _given_\w+: Value = [^\n]*\{\s*\/\/ (\w+)\(\)/',$code,$method) ? strtolower(preg_replace('/(?<=[a-z0-9])(?=[A-Z])/','_',$method[1])) : null;
    }

    // The file with calls in the place of these functions, and only what the rest of it names at its start.
    private function without(array $file, array $moved): string
    {
        $rest=preg_replace_callback('/\x01(\w+)\x02/',static fn($found)=>isset($moved[$found[1]]) ? '' : $file['functions'][$found[1]]['code'],$file['rest']);
        $blank=preg_replace_callback(RUST_TEXT,static fn($found)=>preg_replace('/[^\n]/',' ',$found[0]),$rest);
        preg_match_all('/\bproject_\w+(?=\()/',$blank,$calls,PREG_OFFSET_CAPTURE);
        foreach (array_reverse($calls[0]) as [$name,$at]) if (isset($moved[$name])) $rest=substr_replace($rest,'project::'.$moved[$name],$at,strlen($name));
        preg_match_all('/\w+/',$blank,$found);
        $words=array_flip($found[0]);
        $isUsed=static fn(string $name): bool=>isset($words[preg_replace('/^r#/','',$name)]);
        $head=$file['top'];
        foreach ($file['blocks'] as [$kind,$lines,$written]) {
            if ($kind==='') {
                $enums=array_filter(array_keys($file['names']['enum']),$isUsed);
                if ($enums) $head.='use enums::{'.implode(', ',$enums)."};\n";
                continue;
            }
            // The steps read these names in their texts.
            if ($kind!=='php_use') $lines=array_filter($lines,static fn($line)=>$isUsed($kind==='classes' ? (preg_match('/ as (\w+) \{/',$line,$alias) ? $alias[1] : self::last(strtok($line,'{'))) : trim(strtok($line,'('))));
            if ($lines) $head.="$kind! {\n".implode("\n",$lines)."\n}\n";
        }
        return $head.$rest;
    }

    private function header(array $names): string
    {
        $about=array_map(static fn($key)=>explode("\0",$key),array_flip($this->items));
        $classes=$methods=$functions=$enums=$of=[];
        foreach ($names as $id=>$name) {
            [$kind,$php,$parameters]=$about[$id];
            if ($kind==='enum') $enums[]=$name;
            elseif ($kind==='class') $classes[$php]=$name;
            elseif (str_starts_with($php,'const ')) $of[substr($kind,3)]['const'][]=$name;
            else {
                $isFunction=$kind==='function';
                $line="$name($parameters)".(($isFunction ? preg_replace('/^r#/','',$name) : self::camel($name))===$php ? '' : " = \"$php\"").';';
                if ($isFunction) $functions[]=$line;
                elseif ($kind==='method') $methods[]=$line;
                else $of[substr($kind,3)]['fn'][]=$line;
            }
        }
        ksort($classes,SORT_STRING|SORT_FLAG_CASE);
        $head="strict_types!();\n";
        foreach ($classes as $path=>$alias) {
            $items=[];
            if ($const=$of[$path]['const'] ?? null) {
                sort($const,SORT_STRING);
                $items[]='const '.implode(', ',$const).';';
            }
            $own=$of[$path]['fn'] ?? [];
            sort($own,SORT_STRING);
            $classes[$path]="    $path".($alias===self::last($path) ? '' : " as $alias").' {'.($items || $own ? ' '.implode(' ',[...$items,...$own]).' ' : '')."}\n";
        }
        if ($classes) $head.="classes! {\n".implode('',$classes)."}\n";
        foreach (['methods'=>$methods,'functions'=>$functions] as $kind=>$lines) if ($lines) {
            sort($lines,SORT_STRING);
            $head.="$kind! {\n    ".implode("\n    ",$lines)."\n}\n";
        }
        sort($enums,SORT_STRING|SORT_FLAG_CASE);
        return $head.($enums ? 'use enums::{'.implode(', ',$enums)."};\n" : '');
    }

    private static function last(string $class): string
    {
        return trim(substr(strrchr("::$class",':'),1));
    }

    // As `camel` of testing.rs.
    private static function camel(string $name): string
    {
        return preg_replace_callback('/(?<=[^_])_+(\w)/',static fn($found)=>strtoupper($found[1]),preg_replace('/^r#/','',$name));
    }
}
