<?php
declare(strict_types=1);

// Rust has the body of a function of the project where the test calls it, so a function that is called a hundred times
// was compiled a hundred times. Here the bodies that are the same, but for the names of their variables, become one
// function of Rust, which takes what the body uses of the test.
//
// ownBody() writes each as `let _given_1_2: Value = '_given_1_2: { ... };`. Whatever this can't read stays as it was.
final class SharedFunctions
{
    // What the test has, with how a function takes it.
    private const TAKEN=['app'=>['&mut app','&mut Application'],'page'=>['&page','&{engine}laravel_browser::Page'],'browser'=>['&browser','&{engine}TestApp'],
        '_checks'=>['&_checks','&std::rc::Rc<std::cell::Cell<usize>>']];
    // The variables that always hold a Value.
    private const VALUE='/^_(?:result|local|param|actual|given|coalesce|dataset|choice)_\d+(?:_\d+)?$/';
    private const NAMES='/\'?\b[A-Za-z_]\w*/';
    private const LONG=40;
    // Another file can have the same one, see ProjectModule.
    private const SHORT=12;
    private array $texts=[];
    private array $functions=[];
    private array $names=[];
    private string $module;

    private function __construct(private bool $portable=false) {}

    public static function of(string $body): string
    {
        return (new self)->share($body);
    }

    // For a file whose functions run on either engine: the crate says which page and which TestApp those are.
    public static function portable(string $body): string
    {
        return (new self(true))->share($body);
    }

    private function share(string $body): string
    {
        if (!str_contains($body,'let _given_') || str_contains($body,"\x01")) return $body;
        $this->module=substr(hash('sha256',$body),0,6);
        // Braces and names in a text or in a comment are not of the code.
        $code=preg_replace_callback(RUST_TEXT,function ($found): string {
            $at=$this->texts[$found[0]] ??= count($this->texts);
            return "\x01$at\x02";
        },$body);
        // The role adapter can be inside of a test, with functions of its own.
        $pieces=preg_split('/^(?=(?:pub\(super\) )?async fn pest_)/m',$code);
        // What calls itself stays as it is.
        $first=$this->portable && !preg_match('/^(?:pub\(super\) )?async fn pest_/',$pieces[0]) ? array_shift($pieces) : '';
        $known=$shapes=[];
        do {
            $blocks=[];
            foreach ($pieces as $at=>$piece) foreach ($this->innermost($piece) as [$from,$length,$name,$inside]) {
                // Its names and its values stay the same while its blocks become calls.
                $known[$at] ??= [self::declared($piece),self::values($piece),self::engine($piece)==='' ? '' : 'direct'];
                // A block that no other one is like is asked about in every round.
                $shape=$shapes[$at][$inside] ??= $this->shape($inside,$known[$at][0],$known[$at][1]) ?? false;
                // The page of one engine is not the one of the other.
                if ($shape) $blocks[$shape[0]."\0".$known[$at][2]][]=[$at,$from,$length,$name,$shape[1]];
            }
            $changes=[];
            foreach ($blocks as $shape=>$calls) {
                // The compiler takes longer with one long function than with its parts.
                if (count($calls)<2 && substr_count($shape,"\n")<($this->portable ? self::SHORT : self::LONG)) continue;
                $function=$this->write($shape,$calls[0][4],$pieces[$calls[0][0]]);
                // A closure that the application calls waits for nothing.
                [$before,$after]=$this->waits($shape) ? ['Box::pin(',').await?;'] : ['','?;'];
                foreach ($calls as [$at,$from,$length,$name,$taken])
                    $changes[$at][$from]=[$length,"let $name: Value = $before$function(".implode(', ',array_map(static fn($one)=>self::TAKEN[$one][0] ?? "$one.clone()",$taken)).')'.$after];
            }
            foreach ($changes as $at=>$ones) {
                ksort($ones);
                $written='';
                $end=0;
                foreach ($ones as $from=>[$length,$call]) {
                    $written.=substr($pieces[$at],$end,$from-$end).$call;
                    $end=$from+$length;
                }
                $pieces[$at]=$written.substr($pieces[$at],$end);
            }
            // The ones that only occur once keep their place, and are part of the one around them. A block whose parts
            // became calls is compared first.
            $this->opened=false;
            if (!$changes) $this->alone($pieces);
        } while ($changes || $this->opened);
        $texts=array_flip($this->texts);
        return preg_replace_callback('/\x01(\d+)\x02/',static fn($found)=>$texts[(int)$found[1]],$first.str_replace("\x03",'{',implode('',$pieces)).implode('',$this->functions));
    }

    private bool $opened=false;
    private const BLOCK='/let (_given_\d+_\d+): Value = (?:\'\1: )?\{/';

    // The blocks without another one inside: [start, length, name, code].
    private function innermost(string $piece): array
    {
        $found=[];
        preg_match_all(self::BLOCK,$piece,$starts,PREG_OFFSET_CAPTURE|PREG_SET_ORDER);
        foreach ($starts as $i=>[[$start,$from],[$name]]) {
            $end=$this->endOf($piece,$from+strlen($start));
            if ($end===null || ($starts[$i+1][0][1] ?? PHP_INT_MAX)<$end) continue;
            $found[]=[$from,$end-$from,$name,substr($piece,$from,$end-$from)];
        }
        return $found;
    }

    // Those that stay are read as code of the block around them from here on.
    private function alone(array &$pieces): void
    {
        foreach ($pieces as &$piece) foreach (array_reverse($this->innermost($piece)) as [$from,,,$inside]) {
            $this->opened=true;
            $piece[$from+strpos($inside,'{')]="\x03";
        }
    }

    // After the `};` of the brace that opens before $from.
    private function endOf(string $code, int $from): ?int
    {
        for ($depth=1; $depth; ) {
            $from+=strcspn($code,"{}\x03",$from);
            if ($from>=strlen($code)) return null;
            $depth+=$code[$from++]==='}' ? -1 : 1;
        }
        return ($code[$from] ?? '')===';' ? $from+1 : null;
    }

    // [the code with its variables numbered as they appear, what it takes], or null when it has to stay.
    private function shape(string $inside, array $outside, array $values): ?array
    {
        // Another page, the role adapter, which is a module of the test, or an end that is not its own.
        if (preg_match('/\blet (?:mut )?(?:page|browser|app|_checks)\b|\bbrowser\.visit|\bbrowser_roles\b/',$inside) || self::endsTest($inside)) return null;
        preg_match_all("/'(_\w+)\b/",$inside,$labels);
        foreach (array_unique($labels[1]) as $label) if (!str_contains($inside,"'$label: ")) return null;
        $taken=$numbers=[];
        $isLate=false;
        preg_match_all(self::NAMES,$inside,$names,PREG_OFFSET_CAPTURE);
        $own=self::declared($inside);
        foreach ($names[0] as [$name,$at]) {
            // A closure can have a parameter with the name of what is around it.
            if (isset(self::TAKEN[$name]) && !($at && $inside[$at-1]==='.')) $taken[$name]=true;
            if ($name[0]==="'" || isset($own[$name]) && $own[$name]<=$at) continue;
            // The name of a method or a field.
            if ($at && $inside[$at-1]==='.' && ($inside[$at-2] ?? '')!=='.') continue;
            if (isset($own[$name]) && !isset(self::TAKEN[$name])) return null;
            if (isset(self::TAKEN[$name])) continue;
            if (preg_match(self::VALUE,$name)) {
                if (preg_match('/\b'.$name.' = (?!=)/',$inside) || !isset($values[$name])) return null;
                $taken[$name]=true;
            } elseif (isset($outside[$name]) || preg_match('/_\d+$/',$name) && $name[0]==='_') return null;
        }
        $code=preg_replace_callback("/(?<!\w)('?)(_[a-z_]+?)_(\d+(?:_\d+)?)(_[a-z]\w*)?\b/",static function ($found) use (&$numbers): string {
            $name=ltrim($found[0],"'");
            $numbers[$name] ??= count($numbers);
            return $found[1].$found[2].'_'.$numbers[$name].($found[4] ?? '');
        },$inside);
        // In the order of the calls, which is the one of the code.
        return [$code."\0".implode(',',array_map(static fn($name)=>isset(self::TAKEN[$name]) ? $name : preg_replace('/_\d+(?:_\d+)?$/','',$name).'_'.$numbers[$name],array_keys($taken))),array_keys($taken)];
    }

    // Whether it has a `return` of the test, other than its failure, which goes up through the function as well.
    private static function endsTest(string $code): bool
    {
        if (!preg_match('/\breturn (?!Err\()/',$code)) return false;
        $open=[];
        preg_match_all('/((?:\basync(?: move)?|\|[^|{};]*\|(?: -> [^{};]+?)?) )?[{\x03]|}|\breturn (?!Err\()/',$code,$found,PREG_SET_ORDER);
        foreach ($found as $one) {
            if ($one[0]==='}') array_pop($open);
            elseif (!str_starts_with($one[0],'return')) $open[]=($one[1] ?? '')!=='';
            elseif (!in_array(true,$open,true)) return true;
        }
        return false;
    }

    // The names that begin in this code, with where the first one does.
    private static function declared(string $code): array
    {
        $own=[];
        // In a `let`, in a pattern of `for`, `match` and `if let`, and in the parameters of a closure.
        preg_match_all('/\blet (?:mut )?([^=;]+?)(?:: [^=;]+)? =|\bfor ([^{};]+?) in\b|[{,}]\s*([^{};,=]+?) => |\|([^|{};]*)\||(\w+) @/',$code,$found,PREG_OFFSET_CAPTURE|PREG_SET_ORDER);
        foreach ($found as $one) foreach (array_slice($one,1) as [$pattern,$at]) {
            if ($at<0) continue;
            preg_match_all('/(?<![\w:.])[a-z_]\w*\b(?!\s*(?:[(!]|::))/',$pattern,$names,PREG_OFFSET_CAPTURE);
            foreach ($names[0] as [$name,$in]) if (!in_array($name,['mut','ref','_'],true)) $own[$name]=min($own[$name] ?? PHP_INT_MAX,$at+$in);
        }
        return $own;
    }

    // The names that the test gives a Value once: a function takes a copy, so what it changes would be lost. The cells
    // that a closure shares are no values.
    private static function values(string $piece): array
    {
        preg_match_all('/\blet (_\w+)(?:: Value)? = (?!Shared|std::|&|\||async|move)|\b(_dataset_\d+)\b/',$piece,$found);
        return array_flip(array_filter([...$found[1],...$found[2]]));
    }

    // The names of the direct engine that the test has at its start.
    private static function engine(string $piece): string
    {
        return preg_match('/^    #\[allow\(unused_imports\)\]\n    use on_direct::\{[^}]*\};\n/m',$piece,$found) ? $found[0] : '';
    }

    private function waits(string $code): bool
    {
        return !$this->portable || str_contains($code,'.await');
    }

    private function write(string $shape, array $taken, string $piece): string
    {
        [$code,$names]=explode("\0",$shape);
        $uses=self::engine($piece);
        $engine=$uses==='' ? '' : 'on_direct::';
        $name='project_'.$this->module.'_'.count($this->functions);
        if ($this->portable) {
            // By the name of the method, which ownBody() writes first in the block.
            $name='project_'.(preg_match('/^[^\n]*\{\s*\x01(\d+)\x02/',$code,$first) && preg_match('/^\s*\/\/ (\w+)\(\)$/',array_search((int)$first[1],$this->texts,true),$method)
                ? strtolower(preg_replace('/(?<=[a-z0-9])(?=[A-Z])/','_',$method[1])) : 'part');
            $times=$this->names[$name]=($this->names[$name] ?? 0)+1;
            if ($times>1) $name.="_$times";
            if ($uses!=='') $uses="    #[cfg(direct_engine)]\n".$uses;
        }
        $parameters=[];
        foreach ($names==='' ? [] : explode(',',$names) as $one) $parameters[]="$one: ".(($this->portable && $engine!=='' ? ['page'=>'&EnginePage','browser'=>'&EngineApp'][$one] ?? null : null) ??
            str_replace('{engine}',$engine,self::TAKEN[$one][1] ?? 'Value'));
        preg_match('/^let (\w+)/',$code,$given);
        $code=str_replace(['&mut app,','&mut app)'],['&mut *app,','&mut *app)'],str_replace("\x03",'{',$code));
        $this->functions[]="#[allow(unused_labels, unused_variables)]\n".($this->waits($code) ? 'async ' : '')."fn $name(".implode(', ',$parameters).") -> Result<Value> {\n$uses    $code\n    Ok($given[1])\n}\n";
        return $name;
    }
}
