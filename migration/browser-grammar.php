<?php
declare(strict_types=1);

// Reads browser-selectors.grammar, whose first lines say how it is written. src/direct/grammar.rs does the
// same when a test runs.
final class BrowserGrammar
{
    // Each rule as a tree of lists: what it is, and its parts.
    private array $rules=[];
    private array $tokens=[];
    private int $at=0;
    // The text being read, and where each rule can end from each place of it.
    private string $text='';
    private array $known=[];

    public static function selectors(): self
    {
        static $grammar;
        return $grammar ??= new self(file_get_contents(__DIR__.'/browser-selectors.grammar'));
    }

    public function __construct(string $source)
    {
        foreach (preg_split('/\n(?! )/',$source) as $line) {
            if ($line==='' || $line[0]==='#') continue;
            [$name,$body]=preg_split('/\s*=\s*/',$line,2);
            // A slash or a quote in an expression is written `\/`, and one in a text can't be.
            preg_match_all('~\'[^\']*\'|/(?:[^/\\\\]|\\\\.)+/|[a-z][a-z-]*|[()|*+?!<>]|\S~s',$body,$tokens);
            [$this->tokens,$this->at]=[$tokens[0],0];
            $this->rules[$name]=$this->either();
            if ($this->at<count($this->tokens)) throw new RuntimeException("The rule $name of the grammar has something else at {$this->tokens[$this->at]}");
        }
        array_walk_recursive($this->rules,function (mixed $part,int|string $key): void {
            if (is_string($part) && str_starts_with($part,'@') && !isset($this->rules[substr($part,1)])) throw new RuntimeException("The grammar has no rule $part");
        });
    }

    private function either(): array
    {
        $ways=[$this->sequence()];
        while (($this->tokens[$this->at] ?? null)==='|') { $this->at++; $ways[]=$this->sequence(); }
        return count($ways)>1 ? ['either',$ways] : $ways[0];
    }

    private function sequence(): array
    {
        $parts=[];
        while (!in_array($this->tokens[$this->at] ?? '|',['|',')'],true)) {
            $part=$this->part();
            while (in_array($sign=$this->tokens[$this->at] ?? '',['*','+','?'],true)) { $this->at++; $part=[$sign,$part]; }
            $parts[]=$part;
        }
        return ['all',$parts];
    }

    private function part(): array
    {
        $token=$this->tokens[$this->at++];
        if ($token==='!') return ['!',$this->part()];
        if ($token==='(' || $token==='<') {
            $inside=$token==='(' ? $this->either() : ['rule','@'.$this->tokens[$this->at++]];
            if (($this->tokens[$this->at++] ?? '')!==($token==='(' ? ')' : '>')) throw new RuntimeException('The grammar has a bracket that nothing closes');
            return $token==='(' ? $inside : ['json',$inside[1]];
        }
        return match(true) {
            $token[0]==="'"=>['text',substr($token,1,-1)],
            $token[0]==='/'=>['expression','/'.substr($token,1,-1).'/Au'],
            default=>['rule','@'.$token],
        };
    }

    // Whether all of a text is a selector.
    public function reads(string $text): bool
    {
        return mb_check_encoding($text,'UTF-8') && $this->is('@selector',$text);
    }

    // The words that the expressions of a rule name, such as every role.
    public function words(string $rule): array
    {
        $words=[];
        array_walk_recursive($this->rules[$rule],static function (mixed $part) use (&$words): void {
            if (is_string($part) && $part[0]==='/' && preg_match_all('/[a-z]{3,}/',$part,$found)) array_push($words,...$found[0]);
        });
        return $words;
    }

    private function is(string $rule,string $text): bool
    {
        [$before,$known]=[$this->text,$this->known];
        [$this->text,$this->known]=[$text,[]];
        try {
            return isset($this->ends(['rule',$rule],0)[strlen($text)]);
        } finally {
            [$this->text,$this->known]=[$before,$known];
        }
    }

    // Where a part can end if it begins at $at, as keys.
    private function ends(array $part,int $at): array
    {
        [$kind,$value]=$part;
        switch ($kind) {
            case 'rule':
                return $this->known[$value][$at] ??= $this->ends($this->rules[substr($value,1)],$at);
            case 'text':
                return substr_compare($this->text,$value,$at,strlen($value))===0 ? [$at+strlen($value)=>true] : [];
            case 'expression':
                return preg_match($value,$this->text,$found,0,$at) ? [$at+strlen($found[0])=>true] : [];
            case 'either':
                $ends=[];
                foreach ($value as $way) $ends+=$this->ends($way,$at);
                return $ends;
            case 'all':
                $ends=[$at=>true];
                foreach ($value as $next) $ends=$this->after($ends,$next);
                return $ends;
            case '!':
                return $this->ends($value,$at) ? [] : [$at=>true];
            case '?':
                return [$at=>true]+$this->ends($value,$at);
            case '*':
            case '+':
                $ends=$last=$kind==='*' ? [$at=>true] : $this->ends($value,$at);
                while ($last=array_diff_key($this->after($last,$value),$ends)) $ends+=$last;
                return $ends;
            default:
                if (!preg_match('/"(?:[^"\\\\]|\\\\.)*"/As',$this->text,$found,0,$at)) return [];
                $inside=json_decode($found[0]);
                return is_string($inside) && $this->is($value,$inside) ? [$at+strlen($found[0])=>true] : [];
        }
    }

    private function after(array $places,array $part): array
    {
        $ends=[];
        foreach ($places as $at=>$_) $ends+=$this->ends($part,$at);
        return $ends;
    }
}
