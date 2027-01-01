<?php
declare(strict_types=1);

// The role adapter of a project, tests/support/browser_roles.rs, on the direct engine. It is Rust written for
// the types of Playwright: its own source, with the names of the direct engine in their place, is compiled a
// second time. That needs everything it does with a page to exist there, so this follows the type of each value
// from the signatures. What it can't follow is a reason to stay on Playwright, never a guess.
final class RoleAdapter
{
    // What a value of the browser can do: the method, and the type it gives. '' is any value without a page.
    private const METHODS=[
        'TestApp'=>['url'=>'','request'=>'','assert_visibility'=>'','assert_enabled'=>'','first_visible'=>'','first_enabled'=>'',
            'poll_visibility'=>'','wait_until_gone'=>'','goto_frontend'=>'','goto_frontend_with_options'=>'','fixture_directory'=>'',
            'php_http_total'=>'','php_mail_count'=>'','php_mail_total'=>'','php_pushed_count'=>'','php_bus_count'=>'','php_mail_recipient_count'=>'',
            'assert_php_dispatched'=>'','assert_php_recipient'=>'','assert_sent'=>'','assert_queued'=>'','assert_pushed'=>''],
        'Page'=>['visit'=>'Page','click'=>'Page','press'=>'Page','fill'=>'Page','assert_see'=>'Page','assert_dont_see'=>'Page',
            'assert_path'=>'Page','text'=>'','url'=>'','playwright'=>'Tab'],
        'Tab'=>['url'=>'','title'=>'','content'=>'','goto'=>'Response','reload'=>'Response','go_back'=>'Response','go_forward'=>'Response',
            'evaluate'=>'','wait_for_function'=>'Handle','wait_for_load_state'=>'','wait_for_url'=>'','context'=>'Context',
            'set_extra_http_headers'=>'','add_init_script'=>'','set_default_navigation_timeout'=>'',
            'local_storage'=>'Storage','session_storage'=>'Storage',...self::FINDERS],
        'Locator'=>['first'=>'Locator','last'=>'Locator','nth'=>'Locator','visible'=>'Locator',...self::FINDERS,
            'click'=>'','dblclick'=>'','fill'=>'','clear'=>'','press'=>'','press_sequentially'=>'','check'=>'','uncheck'=>'','hover'=>'','focus'=>'',
            'inner_text'=>'','inner_html'=>'','text_content'=>'','input_value'=>'','get_attribute'=>'','all_inner_texts'=>'','is_checked'=>'',
            'is_enabled'=>'','is_disabled'=>'','is_visible'=>'','is_hidden'=>'','count'=>'','wait_for'=>'','set_input_files'=>''],
        'Context'=>['cookies'=>'','add_cookies'=>'','clear_cookies'=>'','storage_state'=>'','set_storage_state'=>'','set_extra_http_headers'=>'',
            'add_init_script'=>'','set_offline'=>'','request'=>'Requests'],
        'Storage'=>['get_item'=>'','set_item'=>'','remove_item'=>'','clear'=>'','items'=>''],
        'Requests'=>['get'=>'Answer','post'=>'Answer','put'=>'Answer','patch'=>'Answer','delete'=>'Answer','head'=>'Answer','fetch'=>'Answer',
            'cookies'=>'','add_cookies'=>'','clear_cookies'=>'','dispose'=>''],
        'Answer'=>['url'=>'','status'=>'','ok'=>'','body'=>'','text'=>'','json'=>'','dispose'=>''],
        'Expectation'=>['with_timeout'=>'Expectation','with_poll_interval'=>'Expectation','to_be_visible'=>'','to_be_hidden'=>'','to_contain_text'=>''],
        'Response'=>[],'Handle'=>[],
        'GotoOptions'=>['timeout'=>'GotoOptions','wait_until'=>'GotoOptions'],
        'ClickOptions'=>['force'=>'ClickOptions','click_count'=>'ClickOptions','button'=>'ClickOptions','modifiers'=>'ClickOptions','build'=>'ClickOptions'],
        'PressSequentiallyOptions'=>['delay'=>'PressSequentiallyOptions','build'=>'PressSequentiallyOptions'],
        'WaitForFunctionOptions'=>['timeout'=>'WaitForFunctionOptions'],
    ];
    private const FINDERS=['locator'=>'Locator','get_by_text'=>'Locator','get_by_label'=>'Locator','get_by_placeholder'=>'Locator',
        'get_by_test_id'=>'Locator','get_by_role'=>'Locator'];
    // Their options, last, have to be None: this engine has none of them.
    private const WITHOUT_OPTIONS=['Tab.reload','Tab.go_back','Tab.go_forward','Locator.fill','Locator.clear','Locator.press','Locator.check',
        'Locator.uncheck','Locator.hover','Locator.input_value','Locator.set_input_files','Context.storage_state'];
    // Which of their arguments is a selector.
    private const SELECTORS=['Tab.locator'=>0,'Locator.locator'=>0,'Page.click'=>0,'Page.fill'=>0,'Page.text'=>0,'TestApp.assert_visibility'=>1,
        'TestApp.assert_enabled'=>1,'TestApp.first_visible'=>1,'TestApp.first_enabled'=>1,'TestApp.poll_visibility'=>1,'TestApp.wait_until_gone'=>1];
    // The types of Playwright by the names a project gives them.
    private const TYPES=['Page'=>'Tab','Locator'=>'Locator','BrowserContext'=>'Context','WebStorage'=>'Storage','APIRequestContext'=>'Requests',
        'APIResponse'=>'Answer','GotoOptions'=>'GotoOptions','ClickOptions'=>'ClickOptions','PressSequentiallyOptions'=>'PressSequentiallyOptions',
        'WaitForFunctionOptions'=>'WaitForFunctionOptions','WaitUntil'=>'','MouseButton'=>'','KeyboardModifier'=>'',
        // The same type on both engines: it holds only data.
        'AriaRole'=>'*','ClearCookiesOptions'=>'*','Cookie'=>'*','FetchOptions'=>'*','GetByRoleOptions'=>'*','LocalStorageItem'=>'*','Origin'=>'*',
        'StorageState'=>'*','WaitForOptions'=>'*','WaitForState'=>'*'];
    // What follows the name of a type that isn't the same on both.
    private const MEMBERS=['GotoOptions'=>['new','default'],'ClickOptions'=>['builder','default'],'PressSequentiallyOptions'=>['builder','default'],
        'WaitForFunctionOptions'=>['default'],'WaitUntil'=>['Load','DomContentLoaded','NetworkIdle','Commit'],'MouseButton'=>['Left','Right','Middle'],
        'KeyboardModifier'=>['Alt','Control','ControlOrMeta','Meta','Shift'],'Error'=>['Timeout','AssertionTimeout']];
    // What a value of any type can do, and stays what it is.
    private const SAME=['clone','to_owned','unwrap','expect','map_err','as_ref','as_mut','borrow','ok','ok_or','ok_or_else','or_else','into','cloned','copied',
        'with_context','collect','rev','enumerate','peekable','skip','step_by','flatten','take','iter_mut','last_mut','first_mut','get_mut','borrow_mut',
        'entry','or_insert','iter','into_iter','next','inspect_err','lock','deref','boxed'];
    private const PLAIN=['is_ok','is_err','is_some','is_none','err','unwrap_err','expect_err','len','is_empty'];
    // What takes a closure and gives what it does, and what only asks it.
    private const GIVES=['map','then','and_then','or_else','unwrap_or_else','map_or','map_or_else','filter_map','flat_map'];
    private const ASKS=['all','any','filter','find','position','for_each','retain','take_while','skip_while','sort_by','sort_by_key','max_by_key','min_by_key',
        'is_some_and','is_ok_and','is_none_or','inspect'];
    private const WRAPPERS=['Ok','Some','pin','new','from','timeout','timeout_at','unconstrained','ready'];
    private const LABELS=['TestApp'=>'TestApp','Page'=>'Page','Tab'=>'playwright()','Locator'=>'Locator','Context'=>'BrowserContext','Storage'=>'WebStorage',
        'Requests'=>'APIRequestContext','Answer'=>'APIResponse','Response'=>'Response','Handle'=>'JSHandle','Expectation'=>'Expectation'];
    private const DIRECT='::laravel_testing::direct';
    private const UNKNOWN='?';

    // Null, or why the adapter stays on Playwright.
    public ?string $gap=null;
    // Its source, against the direct engine.
    public string $source='';
    // A static of the adapter lives in one test, where Playwright's copy of it does.
    public bool $hasStatics=false;
    // The files it is made of, from the root of the crate.
    public array $files=[];

    private array $tokens=[];
    private array $pairs=[];
    private array $ends=[];
    private array $bindings=[];
    private array $functions=[];
    private array $fields=[];
    private array $imports=[];
    // type Screen = Page; and the type it names.
    private array $aliases=[];
    // use panel::Screen as Own; and what it is there.
    private array $renamed=[];
    // The functions that give a type that their caller chooses.
    private array $generic=[];
    // And the ones that can put a page in what they borrow.
    private array $filling=[];
    // The fields whose type is one that their struct is given, and the ones of variants that have a type of their own.
    private array $loose=[];
    private array $plain=[];
    // Where the body of each function begins.
    private array $bodies=[];
    private array $implementations=[];
    private array $busy=[];
    // The words of prepare_panel_admin.
    private ?array $panel=null;

    public static function at(string $path): self
    {
        static $read=[];
        return $read[$path.filemtime($path)] ??= new self($path);
    }

    // It is compiled as it was translated: a file that changed since then stops the build.
    public function guard(): string
    {
        $configured=getenv('LARAVEL_TEST_BROWSER_ROLES');
        $guard='';
        foreach ($this->files as $name=>$source) {
            $sum=0;
            foreach (unpack('C*',$source) as $byte) $sum=($sum*257+$byte)%9007199254740881;
            $file=$configured && $name===array_key_first($this->files) ? 'env!("LARAVEL_TEST_BROWSER_ROLES")' : 'concat!(env!("CARGO_MANIFEST_DIR"), '.quoteRs("/$name").')';
            $guard.="const _: () = assert!(laravel_testing::direct::is_source(include_bytes!($file), $sum), \"the role adapter changed after the translation: translate again\");\n";
        }
        return $guard;
    }

    private function __construct(private readonly string $path)
    {
        try {
            $this->tokens=$this->read($path,0);
            $this->pair();
            $this->rename();
            $this->declare();
            $this->check();
            foreach ($this->tokens as [$kind,$text,$space]) $this->source.=$space.$text;
            $this->source=trim($this->source)."\n";
        } catch (RoleAdapterGap $gap) {
            $this->gap='the role adapter uses '.$gap->getMessage();
        }
    }

    private static function leave(string $what): never
    {
        throw new RoleAdapterGap($what);
    }

    // --- Its words ------------------------------------------------------------------------------------------

    // Rust as [kind, text, the space before it], without its comments.
    private static function words(string $source): array
    {
        $words=[];
        $space='';
        for ($at=0; $at<strlen($source); $at+=strlen($text)) {
            foreach (['space'=>'\s+','line'=>'\/\/[^\n]*','comment'=>'(\/\*(?:[^*\/]|\*(?!\/)|\/(?!\*)|(?1))*\*\/)',
                'text'=>'(?:b|c)?"(?:[^"\\\\]|\\\\.)*"|(?:b|c)?r(#*)".*?"\1','letter'=>'b?\'(?:\\\\(?:u\{[^}]*\}|x[0-9a-fA-F]{2}|.)|[^\\\\\'])\'','life'=>'\'[A-Za-z_]\w*',
                'name'=>'(?:r#)?[A-Za-z_]\w*','number'=>'\d\w*(?:\.\d\w*)?',
                'sign'=>'::|->|=>|\.\.=|\.\.\.|\.\.|&&|\|\||==|!=|<=|>=|.'] as $kind=>$pattern) {
                if (preg_match('/\G(?:'.preg_replace('/\\\\1$/','\\\\1',$pattern).')/su',$source,$found,0,$at)) break;
            }
            $text=$found[0] ?? self::leave('text that is no Rust');
            if (in_array($kind,['space','line','comment'],true)) {
                $space=str_contains($text,"\n") || $kind==='line' || str_contains($space,"\n") ? "\n" : ' ';
                continue;
            }
            $words[]=[$kind,$text,$space];
            $space='';
        }
        return $words;
    }

    // The words of a file and of the ones that it includes.
    private function read(string $path, int $depth): array
    {
        if ($depth>8) self::leave('files that include each other');
        $root=realpath(getcwd());
        $source=(string)file_get_contents($path);
        $inside=str_starts_with(realpath($path),$root.'/') ? substr(realpath($path),strlen($root)+1) : null;
        if ($depth && $inside===null) self::leave('a file outside its crate');
        $this->files[$inside ?? $path]=$source;
        $words=self::words($source);
        $out=[];
        $level=0;
        for ($i=0; $i<count($words); $i++) {
            [$kind,$text]=$words[$i];
            if ($text==='{' && $kind==='sign') $level++;
            if ($text==='}' && $kind==='sign') $level--;
            $next=static fn(int $n): string=>$words[$i+$n][1] ?? '';
            if ($text==='include' && $next(1)==='!') {
                if ($next(3)==='concat' && $next(6)==='env' && $next(9)==='"CARGO_MANIFEST_DIR"' && $next(11)===',' && ($words[$i+12][0] ?? '')==='text' && $next(13)===')') {
                    $file=$root.json_decode($next(12));
                    $length=15;
                } elseif (($words[$i+3][0] ?? '')==='text' && $next(4)===')') {
                    $file=dirname($path).'/'.json_decode($next(3));
                    $length=5;
                } else self::leave('an include! of a computed file');
                if (!is_file($file)) self::leave('a file that is missing');
                array_push($out,['space','',"\n"],...$this->read($file,$depth+1));
                $i+=$length-1;
                if (($words[$i+1][1] ?? '')===';') $i++;
                continue;
            }
            // mod sessions; beside the file, or where its path says.
            if ($text==='mod' && ($words[$i+1][0] ?? '')==='name' && $next(2)===';') {
                if ($level) self::leave('a module of another file inside another module');
                $name=$next(1);
                $folder=$depth && isset($this->folders[$path]) ? $this->folders[$path] : dirname($path);
                $file=null;
                if (preg_match('/#\[path=("[^"]+")\](?:pub(?:\([^)]*\))?)?$/D',implode('',array_column(array_slice($out,-12),1)),$given)) {
                    $file=dirname($path).'/'.json_decode($given[1]);
                    for ($n=count($out)-1; $out[$n][1]!=='#'; $n--);
                    array_splice($out,$n,6);
                }
                $file??=is_file("$folder/$name.rs") ? "$folder/$name.rs" : "$folder/$name/mod.rs";
                if (!is_file($file)) self::leave("the module $name, whose file is missing");
                $this->folders[$file]=basename($file)==='mod.rs' ? dirname($file) : dirname($file)."/$name";
                array_push($out,$words[$i],$words[$i+1],['sign','{',' '],...$this->read($file,$depth+1));
                $out[]=['sign','}',"\n"];
                $i+=2;
                continue;
            }
            $out[]=$words[$i];
        }
        return array_values(array_filter($out,static fn($word)=>$word[0]!=='space'));
    }

    private array $folders=[];

    private function text(int $at): string
    {
        return $this->tokens[$at][1] ?? '';
    }

    private function isName(int $at): bool
    {
        return ($this->tokens[$at][0] ?? '')==='name';
    }

    // The bracket that closes each one, and the end of the block that each word is in.
    private function pair(): void
    {
        $open=[];
        $blocks=[count($this->tokens)];
        foreach ($this->tokens as $i=>[$kind,$text]) {
            if ($kind==='sign' && in_array($text,['(','[','{'],true)) $open[]=$i;
            elseif ($kind==='sign' && in_array($text,[')',']','}'],true)) {
                $from=array_pop($open) ?? self::leave('brackets that do not match');
                $this->pairs[$from]=$i;
                $this->pairs[$i]=$from;
            }
        }
        if ($open) self::leave('brackets that do not match');
        foreach ($this->tokens as $i=>[$kind,$text]) {
            $this->ends[$i]=end($blocks);
            if ($kind==='sign' && $text==='{') $blocks[]=$this->pairs[$i];
            if ($kind==='sign' && $text==='}') array_pop($blocks);
        }
    }

    // --- Its paths ------------------------------------------------------------------------------------------

    // Where the names of the browser come from, and the names of the direct engine in their place.
    private function rename(): void
    {
        foreach ($this->tokens as $i=>[$kind,$text]) {
            if ($kind!=='name') continue;
            if (in_array($text,['static','thread_local'],true)) $this->hasStatics=true;
            if (in_array($text,['macro_rules','include_str','include_bytes'],true) && $this->text($i+1)==='!') self::leave("$text!");
            if ($text==='extern') self::leave('extern');
            if ($text==='use') $this->imported($i+1,[],true);
            // JavaScript's expressions, which the direct engine doesn't read.
            if (preg_match('/^(?:name|domain|path)_regex(?:_source|_flags)?$/D',$text)) self::leave("ClearCookiesOptions::$text");
        }
        foreach ($this->tokens as $i=>[$kind,$text]) {
            if ($kind!=='name' || !$this->beginsPath($i)) continue;
            // pub(crate) is right in a module of the tests too.
            if ($text==='crate' && $this->text($i-2)==='pub' && $this->text($i-1)==='(' && $this->text($i+1)===')') continue;
            $path=$this->path($i);
            $this->known($path);
            $before=$this->text($i-1)==='::' ? $i-1 : null;
            if ($text==='crate') $new=self::DIRECT;
            elseif ($text==='laravel_browser' && !isset($this->imports['laravel_browser'])) $new=self::DIRECT;
            elseif ($text==='laravel_testing') $new=self::DIRECT;
            elseif ($text==='playwright_rs' && !isset($this->imports['playwright_rs'])) $new=self::DIRECT.'::playwright_rs';
            else continue;
            if ($this->text($i+1)!=='::' && $this->text($i+1)!=='as') $new.=' as '.$text;
            $this->tokens[$i][1]=$new;
            if ($before!==null) $this->tokens[$before][1]='';
        }
    }

    private function beginsPath(int $i): bool
    {
        if ($this->text($i-1)!=='::') return $this->text($i-1)!=='.';
        // ::laravel_browser, and not the name after another or after <T>.
        return !$this->isName($i-2) && $this->text($i-2)!=='>';
    }

    // The names from $i on: a::b::c, without what a type takes between < and >.
    private function path(int $i): array
    {
        $names=[$this->text($i)];
        while ($this->text($i+1)==='::' && $this->isName($i+2)) $names[]=$this->text($i+=2);
        return $names;
    }

    // Read one tree of a use line, and give the word after it.
    private function imported(int $i, array $before, bool $first=false): int
    {
        if ($this->text($i)==='::') $i++;
        $names=$before;
        while ($this->isName($i) && $this->text($i)!=='as') {
            $names[]=$this->text($i++);
            if ($this->text($i)!=='::') break;
            $i++;
        }
        $isBrowser=self::rooted($names)!==null;
        if ($this->text($i)==='{') {
            $end=$this->pairs[$i];
            for ($i++; $i<$end; $i++) $i=$this->imported($i,$names);
            return $end+1;
        }
        if ($this->text($i)==='*') {
            if ($isBrowser) self::leave(implode('::',$names).'::*');
            return $i+1;
        }
        $isSelf=end($names)==='self' && count($names)>1;
        if ($isSelf) array_pop($names);
        $name=end($names);
        if ($this->text($i)==='as') {
            $name=$this->text(($i+=2)-1);
            if (!$isBrowser && $names) $this->renamed[$name]=end($names);
        }
        if ($isBrowser && !($first && $names===[$name])) {
            // The same name for two things, in two modules.
            if (isset($this->imports[$name]) && $this->imports[$name]!==$names) self::leave("two things named $name");
            $this->imports[$name]=$names;
        }
        return $i;
    }

    // The path inside laravel_browser that these names begin, or null outside of the browser.
    private static function rooted(array $names): ?array
    {
        return match ($names[0] ?? '') {
            'laravel_browser'=>array_slice($names,1),
            'playwright_rs'=>$names,
            'crate'=>match ($names[1] ?? '') { 'laravel_browser'=>array_slice($names,2), default=>['crate',...array_slice($names,1)] },
            'laravel_testing'=>['crate',...array_slice($names,1)],
            default=>null,
        };
    }

    // What a path is: null outside of the browser, or its name in METHODS, '' for data, 'fn' for a function and 'mod' for a module.
    private function known(array $names): ?string
    {
        if (isset($this->imports[$names[0]]) && $this->imports[$names[0]]!==$names) $names=[...$this->imports[$names[0]],...array_slice($names,1)];
        if ($names[0]==='super') {
            self::leave('super');
        }
        $path=self::rooted($names);
        if ($path===null) return null;
        $full=implode('::',$names);
        if (!$path || $path===['crate']) return 'mod';
        if ($path[0]==='crate') {
            if (($path[1] ?? '')!=='TestApp') self::leave($full);
            return isset($path[2]) ? self::leave($full) : 'TestApp';
        }
        if ($path[0]==='Page') return isset($path[1]) ? self::leave($full) : 'Page';
        if ($path===['run']) return 'run';
        if ($path[0]!=='playwright_rs') self::leave($full);
        $path=array_slice($path,1);
        if (($path[0] ?? '')==='protocol') $path=array_slice($path,1);
        elseif ($path===['expect']) return 'expect';
        if (!$path) return 'mod';
        [$type,$member]=$path+[1=>null];
        if (in_array($type,['Error','Result'],true)) {
            if ($member!==null && !in_array($member,self::MEMBERS[$type] ?? [],true)) self::leave($full);
            return '';
        }
        $is=self::TYPES[$type] ?? self::leave($full);
        if ($is==='*') return '';
        if ($member!==null && !in_array($member,self::MEMBERS[$type] ?? [],true)) self::leave($full);
        return $is;
    }

    // --- Its values -----------------------------------------------------------------------------------------

    // The type of the browser that a type names, '' for none.
    private function named(int $from, int $to): string
    {
        $types=[];
        $isPlace=true;
        for ($i=$from; $i<$to; $i++) {
            if (in_array($this->text($i),['(','dyn','impl','fn'],true)) $isPlace=false;
            if ($this->isName($i) && $this->beginsPath($i)) {
                $type=$this->path($i)===['Self'] ? $this->itself($i) : $this->type($i);
                if (!in_array($type,['','mod','run','expect'],true)) $types[$type]=true;
            }
        }
        return !$types ? '' : (count($types)===1 && $isPlace ? array_key_first($types) : self::UNKNOWN);
    }

    // The type that a path names, after its words were changed.
    private function type(int $i): string
    {
        $names=$this->path($i);
        if ($names[0]===self::DIRECT) $names[0]=($names[1] ?? '')==='TestApp' ? 'crate' : 'laravel_browser';
        if ($names[0]===self::DIRECT.'::playwright_rs') $names[0]='playwright_rs';
        $known=$this->known($names);
        if ($known!==null) return $known;
        // Its last name says which one it is, whatever module it is in.
        $type=$this->aliases[$this->original(end($names))] ?? '';
        $owner=count($names)>1 ? $this->aliases[$this->original($names[count($names)-2])] ?? '' : '';
        if ($type!=='' || $owner==='') return $type;
        // type Found = Result<Page, String>; and Found::Ok(page).
        if (in_array(end($names),['Ok','Some','None'],true)) return $owner;
        if (end($names)==='Err') return '';
        return in_array(end($names),self::MEMBERS[$owner] ?? [],true) ? $owner : self::leave(implode('::',$names));
    }

    // The name that something of the adapter has where it is written.
    private function original(string $name): string
    {
        return $this->renamed[$name] ?? $name;
    }

    private function itself(int $i): string
    {
        foreach ($this->implementations as [$from,$to,$type]) if ($i>$from && $i<$to) return $type;
        return '';
    }

    // Move over <...>, and give the word after it.
    private function overGenerics(int $i): int
    {
        if ($this->text($i)!=='<') return $i;
        for ($level=0; $i<count($this->tokens); $i++) {
            if ($this->text($i)==='<') $level++;
            if ($this->text($i)==='>' && !--$level) return $i+1;
            if (in_array($this->text($i),['(','['],true)) $i=$this->pairs[$i];
        }
        return $i;
    }

    // The pieces between commas, each from one word to the one after its last.
    private function pieces(int $from, int $to, string $by=','): array
    {
        $pieces=[];
        $start=$from;
        $isType=false;
        for ($i=$from, $level=0; $i<$to; $i++) {
            $text=$this->text($i);
            if (isset($this->pairs[$i]) && $this->pairs[$i]>$i) { $i=$this->pairs[$i]; continue; }
            // Angles count only where a type is: after a colon, or after ::.
            if ($text===':' || $text==='::' || $text==='->') $isType=true;
            if ($isType && $text==='<') $level++;
            if ($isType && $text==='>' && $level) $level--;
            // |a, b| takes its own commas.
            if ($text==='|' && $this->opensClosure($i)) { $i=$this->closureEnd($i); continue; }
            if ($text===$by && !$level) {
                $pieces[]=[$start,$i];
                $start=$i+1;
                $isType=false;
            }
        }
        if ($start<$to) $pieces[]=[$start,$to];
        return $pieces;
    }

    private function opensClosure(int $i): bool
    {
        return in_array($this->text($i),['|','||'],true) && ($i===0 || in_array($this->text($i-1),['(',',','=','{',';','=>','return','move','&','&&','mut','[',':','async'],true));
    }

    // The | that ends the parameters of a closure.
    private function closureEnd(int $i): int
    {
        if ($this->text($i)==='||') return $i;
        for ($i++; $this->text($i)!=='|'; $i++) {
            if ($i>=count($this->tokens)) self::leave('a closure without an end');
            if (isset($this->pairs[$i]) && $this->pairs[$i]>$i) $i=$this->pairs[$i];
        }
        return $i;
    }

    // Name the values of a pattern. $type is a type, or the words of the expression that gives it. $value are those
    // words too, when a type says it.
    private function bind(int $from, int $to, string|array $type, int $start, int $end, ?array $value=null): void
    {
        $isOne=$to===$from+1 || $to===$from+2 && $this->text($from)==='mut';
        for ($i=$from; $i<$to; $i++) {
            $name=$this->text($i);
            if (!$this->isName($i) || !preg_match('/^_?[a-z]/',$name) || in_array($name,['mut','ref','box','self','true','false'],true) ||
                in_array($this->text($i+1),['::','(','{','!'],true) || $this->text($i-1)==='::') continue;
            // Foo { page: tab } names tab.
            if ($this->text($i+1)===':' && $i+2<$to) continue;
            $given=$type;
            // for (at, link) in links.enumerate()
            if ($i===$from+1 && $this->text($from)==='(' && $this->text($i+1)===',' && is_array($type) && $this->isNumbered($type)) $given='';
            // Foo { page: tab } takes it from page.
            $field=$this->text($i-1)===':' ? $this->text($i-2) : $name;
            for ($n=$from; $n<$i; $n++) {
                if ($this->text($n)==='{' && $this->pairs[$n]>$i) $given=$this->fields[$field] ?? (isset($this->plain[$field]) ? '' : self::UNKNOWN);
                if ($this->text($n)==='Err' && ($this->pairs[$n+1] ?? 0)>$i) $given='';
            }
            $this->bindings[$name][]=[$start,$end,$given,$isOne ? $value : null,$isOne && $to===$from+1];
        }
    }

    // The first of these words outside of brackets.
    private function find(array $words, int $from, int $to): ?int
    {
        for ($i=$from; $i<$to; $i++) {
            if (in_array($this->text($i),$words,true)) return $i;
            if (isset($this->pairs[$i]) && $this->pairs[$i]>$i) $i=$this->pairs[$i];
        }
        return null;
    }

    // Every name that holds a value, with its type and where it is seen.
    private function declare(): void
    {
        $count=count($this->tokens);
        // Until nothing changes, as one may name another that comes after it.
        do {
            $aliases=[];
            for ($i=0; $i<$count; $i++) {
                if ($this->text($i)!=='type' || !$this->isName($i+1)) continue;
                $equal=$this->overGenerics($i+2);
                if ($this->text($equal)!=='=') continue;
                $type=$this->named($equal+1,$this->find([';'],$equal,$count) ?? $count);
                $name=$this->text($i+1);
                $aliases[$name]=isset($aliases[$name]) && $aliases[$name]!==$type ? self::UNKNOWN : $type;
            }
            $isSame=$aliases===$this->aliases;
            $this->aliases=$aliases;
        } while (!$isSame);
        for ($i=0; $i<$count; $i++) {
            if ($this->text($i)!=='impl' || $this->text($i-1)==='->' || in_array($this->text($i-1),[':','&','<',',','('],true)) continue;
            $body=$this->find(['{'],$i,$count) ?? $count;
            $for=$this->find(['for'],$i,$body);
            $type=$this->named(($for ?? $i)+1,$this->find(['where'],$i,$body) ?? $body);
            if ($body<$count) $this->implementations[]=[$body,$this->pairs[$body],$type];
        }
        for ($i=0; $i<$count; $i++) {
            if ($this->text($i)==='struct' && $this->isName($i+1)) {
                $open=$this->overGenerics($i+2);
                $given=array_filter(range($i+2,$open),fn($at)=>$this->isName($at) && in_array($this->text($at-1),['<',','],true));
                $given=['dyn',...array_map($this->text(...),$given)];
                $open=$this->text($open)==='(' ? $open : ($this->find(['{',';'],$open,$count) ?? $count);
                if (!in_array($this->text($open),['{','('],true)) continue;
                foreach ($this->pieces($open+1,$this->pairs[$open]) as $n=>[$from,$to]) {
                    $colon=$this->text($open)==='{' ? $this->find([':'],$from,$to) : null;
                    $name=$colon===null ? (string)$n : $this->text($colon-1);
                    $type=$this->named($colon===null ? $from : $colon+1,$to);
                    if ($this->names($given,$colon ?? $from,$to)) $this->loose[$name]=true;
                    $this->fields[$name]=isset($this->fields[$name]) && $this->fields[$name]!==$type ? self::UNKNOWN : $type;
                }
            }
            // enum Way { Open { at: u32 } }
            if ($this->text($i)==='enum' && $this->isName($i+1) && $this->text($open=$this->overGenerics($i+2))==='{') {
                foreach ($this->pieces($open+1,$this->pairs[$open]) as [$from,$to]) {
                    if ($this->text($to-1)!=='}') continue;
                    foreach ($this->pieces($this->pairs[$to-1]+1,$to-1) as [$first,$last]) {
                        $colon=$this->find([':'],$first,$last);
                        if ($colon!==null && $this->isPrimitive($colon+1,$last)) $this->plain[$this->text($colon-1)]=true;
                    }
                }
            }
            if ($this->text($i)==='fn' && $this->isName($i+1)) $this->function($i);
        }
        for ($i=0; $i<$count; $i++) {
            $text=$this->text($i);
            if ($this->opensClosure($i)) $this->closure($i);
            if (!$this->isName($i)) continue;
            if ($text==='let') $this->let($i);
            if ($text==='for' && ($in=$this->find(['in'],$i,$this->ends[$i]))!==null && ($body=$this->find(['{'],$in,$this->ends[$i]))!==null &&
                $this->text($i+1)!=='<' && !in_array($this->text($i-1),['>'],true) && !$this->isName($i-1)) {
                $this->bind($i+1,$in,[$in+1,$body],$body,$this->pairs[$body]);
            }
            if ($text==='match') $this->arms($i);
            if (in_array($text,['static','const'],true) && $this->isName($i+1) && $this->text($i+2)===':') {
                $end=$this->find(['=',';'],$i,$count) ?? $count;
                $value=$this->text($end)==='=' ? [$end+1,$this->find([';'],$end,$count) ?? $count] : null;
                $this->bindings[$this->text($i+1)][]=[-1,$count,$this->named($i+3,$end),$value,true];
            }
        }
        $this->assign();
    }

    // let mut shown = None; and shown = Some(locator); later: a plain name that is given a value of the browser holds
    // it from the beginning. One whose type is known keeps it, as Rust doesn't change it.
    private function assign(): void
    {
        $assigned=[];
        foreach ($this->tokens as $i=>[$kind,$text]) {
            if ($kind!=='sign' || $text!=='=' || $i===0) continue;
            $from=$this->start($i);
            $before=$from-1;
            while ($this->text($before)==='*') $before--;
            $name=$this->text($from);
            if (!$this->isName($from) || !in_array($this->text($before),[';','{','}','=>','|',''],true)) continue;
            $to=$this->find([';',','],$i+1,$this->ends[$i]) ?? $this->ends[$i];
            // _ = page.click("a") => {} is an arm of select!.
            if ($this->find(['=>'],$i,$to)!==null || $name!=='self' && $this->binding($name,$from)===null) continue;
            // What value() reads the type of the target from: its last field, or the name that it begins with.
            $field=null;
            for ($dot=$this->find(['.'],$from,$i); $dot!==null; $dot=$this->find(['.'],$dot+1,$i)) {
                if ($this->text($dot+1)!=='await' && !in_array($this->text($dot+2),['(','::'],true)) $field=$this->text($dot+1);
            }
            $assigned[]=[$from,$i,$to,$name,$field];
        }
        // Each turn makes one of them better known, from '' on, so it ends.
        $given=[];
        do {
            $isDone=true;
            [$bindings,$fields]=[$this->bindings,$this->fields];
            foreach ($assigned as [$from,$equal,$to,$name,$field]) {
                $type=$this->value($equal+1,$to);
                if ($type==='') continue;
                $found=$field===null ? $this->binding($name,$from) : null;
                $key=$field===null ? "$name $found" : ".$field";
                $holder=$this->value($from,$equal);
                if (isset($given[$key])) {
                    if ($holder==='') self::leave("a page kept in $name");
                    // Two values can have a field of the same name, and a name has one type.
                    if ($field!==null && $holder!==self::UNKNOWN && $holder!==$type) $type=self::UNKNOWN;
                    elseif ($field!==null || $holder!==self::UNKNOWN || $type===self::UNKNOWN) continue;
                } elseif ($holder!=='') continue;
                if ($field===null && ($found===null || $this->bindings[$name][$found][2]===$type)) self::leave("a page kept in $name");
                // What was read from the names before this is read again.
                [$this->bindings,$this->fields]=[$bindings,$fields];
                $given[$key]=true;
                if ($field!==null) $this->fields[$field]=$type;
                else $this->bindings[$name][$found][2]=$type;
                $isDone=false;
                break;
            }
        } while (!$isDone);
    }

    // Whether these words, or what the closure at them is given, are a list with the number of each.
    private function isNumbered(array $words): bool
    {
        $end=$words[0]==='closure' ? $this->caller($words[1])-2 : $words[1];
        return $this->text($end-1)===')' && $this->text($end-3)==='enumerate';
    }

    private function function(int $i): void
    {
        $count=count($this->tokens);
        $open=$this->overGenerics($i+2);
        $close=$this->pairs[$open] ?? self::leave('a function without parameters');
        $body=$this->find(['{',';'],$close,$count) ?? $count;
        $end=$this->find(['where'],$close,$body) ?? $body;
        $type=$this->text($close+1)==='->' ? $this->named($close+2,$end) : '';
        $name=$this->text($i+1);
        $this->functions[$name]=isset($this->functions[$name]) && $this->functions[$name]!==$type ? self::UNKNOWN : $type;
        for ($n=$i+3; $n<$open; $n++) {
            if ($this->isName($n) && in_array($this->text($n-1),['<',','],true) && $this->find([$this->text($n)],$close,$end)!==null) $this->generic[$name]=true;
        }
        if ($this->text($body)!=='{') return;
        $this->bodies[$body]=true;
        if ($name==='prepare_panel_admin') $this->panel=[$body,$this->pairs[$body]];
        foreach ($this->pieces($open+1,$close) as [$from,$to]) {
            $colon=$this->find([':'],$from,$to);
            if ($colon===null) continue;
            $given=$this->named($colon+1,$to);
            if ($given!=='' && $this->text($colon+1)==='&' && in_array('mut',[$this->text($colon+2),$this->text($colon+3)],true)) $this->filling[$name]=true;
            $this->bind($from,$colon,$given,$body,$this->pairs[$body]);
        }
    }

    private function closure(int $i): void
    {
        $close=$this->closureEnd($i);
        if ($close===$i) return;
        $end=$this->bodyEnd($close+1);
        foreach ($this->pieces($i+1,$close) as $n=>[$from,$to]) {
            $colon=$this->find([':'],$from,$to);
            $this->bind($from,$colon ?? $to,$colon===null ? ['closure',$i,$n] : $this->named($colon+1,$to),$close,$end);
        }
    }

    // Where the body of a closure or of an arm ends.
    private function bodyEnd(int $i): int
    {
        $count=count($this->tokens);
        for (; $i<$count; $i++) {
            if (in_array($this->text($i),[',',';',')',']','}'],true)) return $i;
            if (isset($this->pairs[$i]) && $this->pairs[$i]>$i) $i=$this->pairs[$i];
        }
        return $count;
    }

    private function let(int $i): void
    {
        $end=$this->ends[$i];
        $isCondition=in_array($this->text($i-1),['if','while','&&'],true);
        $equal=$this->find(['=',';'],$i,$end) ?? $end;
        $colon=$isCondition ? null : $this->find([':'],$i,$equal);
        if ($this->text($equal)!=='=') {
            $this->bind($i+1,$colon ?? $equal,$colon===null ? self::UNKNOWN : $this->named($colon+1,$equal),$equal,$end);
            return;
        }
        $stop=$this->find($isCondition ? ['{','&&'] : [';','else'],$equal+1,$end) ?? $end;
        $given=[$equal+1,$stop];
        if ($colon!==null) {
            $type=$this->named($colon+1,$equal);
            // let x: _ = and the like say nothing.
            $given=$type==='' && $this->find(['_'],$colon,$equal)!==null ? $given : $type;
        }
        if ($isCondition) {
            $body=$this->find(['{'],$stop,$end) ?? $stop;
            $end=$this->pairs[$body] ?? $end;
        }
        $this->bind($i+1,$colon ?? $equal,$given,$stop,$end,$isCondition ? null : [$equal+1,$stop]);
    }

    private function arms(int $i): void
    {
        $open=$this->find(['{'],$i,$this->ends[$i]);
        if ($open===null) return;
        for ($at=$open+1; $at<$this->pairs[$open];) {
            $arrow=$this->find(['=>'],$at,$this->pairs[$open]);
            if ($arrow===null) return;
            $end=$this->text($arrow+1)==='{' ? $this->pairs[$arrow+1]+1 : $this->bodyEnd($arrow+1);
            $guard=$this->find(['if'],$at,$arrow) ?? $arrow;
            $this->bind($at,$guard,[$i+1,$open],$at,$end);
            $at=$this->text($end)===',' ? $end+1 : $end;
        }
    }

    // Which of the values with this name is in sight at the word $i.
    private function binding(string $name, int $i): ?int
    {
        $found=null;
        foreach ($this->bindings[$name] ?? [] as $n=>[$start,$end]) {
            if ($start<$i && $i<=$end && ($found===null || $start>=$this->bindings[$name][$found][0])) $found=$n;
        }
        return $found;
    }

    // The type of the value named $name at the word $i.
    private function variable(string $name, int $i): string
    {
        if ($name==='self' || $name==='Self') return $this->itself($i);
        $found=$this->binding($name,$i);
        if ($found===null) return preg_match('/^[A-Z]/',$name) || in_array($name,['true','false','_'],true) || isset($this->functions[$name]) ? '' : self::UNKNOWN;
        [,,$type]=$this->bindings[$name][$found];
        if (is_string($type)) return $type;
        $key=$name.$found;
        if (isset($this->busy[$key])) return '';
        $this->busy[$key]=true;
        $type=$type[0]==='closure' ? $this->given($type[1],$type[2]) : $this->value(...$type);
        unset($this->busy[$key]);
        return $this->bindings[$name][$found][2]=$type;
    }

    // What the parameter of a closure without types is: what the method that takes it is called on.
    private function given(int $i, int $n): string
    {
        $open=$this->caller($i);
        // fold(first, |before, one| ...)
        if ($n===0 && in_array($this->text($open-1),['fold','try_fold'],true)) return $this->value(...$this->pieces($open+1,$this->pairs[$open])[0]);
        if ($this->text($open)!=='(' || !$this->isName($open-1)) return self::UNKNOWN;
        if ($this->text($open-2)==='.' && in_array($this->text($open-1),['map_err','unwrap_or_else','or_else','inspect_err','ok_or_else'],true)) return '';
        if ($this->text($open-2)==='.') return $this->value($this->start($open-2),$open-2);
        return isset($this->functions[$this->text($open-1)]) ? self::UNKNOWN : '';
    }

    // The bracket of the call that takes the closure at $i.
    private function caller(int $i): int
    {
        for ($open=$i-1; $open>=0; $open--) {
            if (!isset($this->pairs[$open])) continue;
            if ($this->pairs[$open]>$open) break;
            $open=$this->pairs[$open];
        }
        return $open;
    }

    // A function that puts a page in what it borrows: push(&mut all, page), or one of the adapter whose parameter says it.
    private function fills(string $name, array $pieces, array $types): void
    {
        foreach ($pieces as $n=>[$from]) {
            if ($this->text($from)==='&' && $this->text($from+1)==='mut' && $types[$n]==='') self::leave("a page that $name puts in ".$this->text($from+2));
        }
    }

    // Where the value before the dot at $dot begins.
    private function start(int $dot): int
    {
        for ($i=$dot-1; $i>=0;) {
            $text=$this->text($i);
            if ($text==='?') { $i--; continue; }
            if ($text===')' || $text===']' || $text==='}') {
                $i=$this->pairs[$i];
                if ($text==='}') {
                    while (in_array($this->text($i-1),['async','move','unsafe'],true)) $i--;
                    return $i;
                }
                // name::<T>(...)
                $name=$i-1;
                if ($this->text($name)==='>') {
                    for ($level=0; $name>=0; $name--) {
                        if ($this->text($name)==='>') $level++;
                        if ($this->text($name)==='<' && !--$level) break;
                    }
                    if ($this->text($name-1)==='::') $name--;
                    $name--;
                }
                if ($this->text($name)==='!') $name--;
                // made()() and rows()[0] go on with what is before them.
                if (in_array($this->text($name),[')',']','?'],true)) { $i=$name; continue; }
                if (!$this->isName($name) || in_array($this->text($name),['in','return','if','while','match','await','move','else','mut','let'],true) && $this->text($name-1)!=='.') return $i;
                $i=$name;
            }
            while ($this->text($i-1)==='::' && ($this->isName($i-2) || $this->text($i-2)==='')) $i-=$this->isName($i-2) ? 2 : 1;
            if ($this->text($i-1)!=='.') return $i;
            $i-=2;
        }
        return 0;
    }

    // The type of the value that these words give.
    private function value(int $from, int $to): string
    {
        while ($from<$to && in_array($this->text($from),['&','&&','*','mut','move','return','box'],true)) $from++;
        if ($from>=$to) return '';
        [$type,$i]=$this->first($from,$to);
        while ($i<$to) {
            $text=$this->text($i);
            if ($text==='?') { $i++; continue; }
            if ($text==='[') { $i=$this->pairs[$i]+1; continue; }
            if ($text==='(') {
                if ($type!=='') $type=self::UNKNOWN;
                $i=$this->pairs[$i]+1;
                continue;
            }
            if ($text!=='.') return $this->mixed($from,$to);
            $name=$this->text($i+1);
            if ($name==='await') { $i+=2; continue; }
            $after=$this->text($i+2)==='::' ? $this->overGenerics($i+3) : $i+2;
            if ($this->text($after)==='(') {
                $type=$this->method($type,$i);
                $i=$this->pairs[$after]+1;
                continue;
            }
            $type=$this->fields[$name] ?? ($type==='' ? '' : self::UNKNOWN);
            $i+=2;
        }
        return $type;
    }

    // Words that are more than one value and its methods: plain, when nothing in them is of the browser.
    private function mixed(int $from, int $to): string
    {
        for ($i=$from; $i<$to; $i++) {
            if (!$this->isName($i) || $this->text($i-1)==='.' || $this->text($i-1)==='::' || $this->text($i+1)==='::' || $this->text($i+1)==='!') continue;
            if (isset($this->bindings[$this->text($i)]) && $this->variable($this->text($i),$i)!=='') return self::UNKNOWN;
        }
        return '';
    }

    // What an argument gives: itself, whose type may be known already, or, for a closure, what a call of it does.
    private function argument(int $from, int $to, ?string $type=null): string
    {
        // &(|| page) and unsafe { ...; || page } are their closure.
        while ($from<$to) {
            $text=$this->text($from);
            if (in_array($text,['(','{'],true) && $this->pairs[$from]===$to-1) [$from,$to]=[$text==='{' ? $this->last($from) : $from+1,$to-1];
            elseif (in_array($text,['&','&&','mut','unsafe'],true) || in_array($text,['move','async'],true) && $this->text($from+1)!=='{') $from++;
            else break;
        }
        return $this->opensClosure($from) ? $this->value($this->closureEnd($from)+1,$to) : $type ?? $this->value($from,$to);
    }

    // What the arguments give, each once. To read one twice doubles the work at each level of f(f(f(x))).
    private function made(array $pieces, array $types): array
    {
        return array_values(array_unique(array_filter(array_map(fn($piece,$type)=>$this->argument(...$piece,type: $type),$pieces,$types))));
    }

    // Whether some of these names are among the words.
    private function names(array $names, int $from, int $to): bool
    {
        for ($i=$from; $i<$to; $i++) if (in_array($this->text($i),$names,true)) return true;
        return false;
    }

    private function isPrimitive(int $from, int $to): bool
    {
        for ($i=$from; $i<$to; $i++) {
            if ($this->isName($i) && !preg_match('/^([iu](8|16|32|64|128|size)|f32|f64|bool|char|str|static|String|Option|Vec)$/D',$this->text($i))) return false;
        }
        return true;
    }

    // Slot { value: n } and Slot(n) where a value is taken apart: a name that is nowhere before it.
    private function isPattern(int $open): bool
    {
        for ($i=$open+1; $i<$this->pairs[$open]; $i++) {
            if (!$this->isName($i) || !preg_match('/^[a-z]/',$text=$this->text($i)) || isset($this->functions[$text]) || $this->isPrimitive($i,$i+1)) continue;
            if (in_array($this->text($i-1),['.','::','as'],true) || in_array($this->text($i+1),['.','::','(','!',':','{'],true)) continue;
            if (in_array($text,['ref','mut','true','false','async','await','move','if','else','match','return','let','for','while','loop','in','self','unsafe','break','continue','as'],true)) continue;
            if ($this->binding($text,$i)===null) return true;
        }
        return false;
    }

    // A value goes to a field, and one that says no type for it, as `value: T` does, would lose the page. Rust keeps it
    // out of one that says u32.
    private function holds(string $field, string $type, string $name): void
    {
        // Of the ones with that name, whatever type has them.
        $isTyped=!isset($this->loose[$field]) && (isset($this->fields[$field]) || isset($this->plain[$field]));
        if ($type!=='' && !$isTyped) self::leave("a page in the field $field of $name");
    }

    // The type of the first part of a value, and the word after it.
    private function first(int $i, int $to): array
    {
        [$kind,$text]=$this->tokens[$i];
        if ($text==='(' || $text==='[') {
            $close=$this->pairs[$i];
            $pieces=$this->pieces($i+1,$close);
            $types=array_unique(array_map(fn($piece)=>$this->value(...$piece),$pieces));
            $type=count($types)===1 && ($text==='[' || count($pieces)===1) ? reset($types) : ($types===[] || $types===[''] ? '' : self::UNKNOWN);
            return [$type,$close+1];
        }
        if ($text==='async' && $this->opensClosure($this->text($i+1)==='move' ? $i+2 : $i+1)) return ['',$to];
        if ($text==='async' || $text==='unsafe' || $text==='{') {
            while ($this->text($i)!=='{') if (++$i>=$to) return ['',$to];
            return [$this->tail($i),$this->pairs[$i]+1];
        }
        if ($this->opensClosure($i) || $text==='|' || $text==='||') return ['',$to];
        if ($kind!=='name' && $text!==self::DIRECT) return [$text==='<' ? self::UNKNOWN : '',$i+1];
        if (in_array($text,['if','match','loop','while','for'],true)) return [$this->mixed($i,$to),$to];
        $names=$this->path($i);
        $last=$i;
        while ($this->text($last+1)==='::' && $this->isName($last+2)) $last+=2;
        $next=$last+1;
        if ($this->text($next)==='::') $next=$this->overGenerics($next+1);
        if ($this->text($next)==='!') {
            $close=$this->pairs[$next+1];
            $isJoin=in_array(end($names),['join','try_join','select','vec'],true);
            return [$isJoin ? $this->mixed($next+2,$close) : '',$close+1];
        }
        if ($this->text($next)==='(') return [$this->called($i,$names,$next),$this->pairs[$next]+1];
        if (count($names)===1) {
            // Foo { ... } where a value is.
            if ($this->text($next)==='{' && preg_match('/^[A-Z]/',$text)) return ['',$this->pairs[$next]+1];
            return [$this->variable($text,$i),$next];
        }
        $type=$this->type($i);
        return [in_array($type,['mod','run','expect'],true) ? '' : $type,$next];
    }

    // The last value of a block.
    private function tail(int $open): string
    {
        return $this->value($this->last($open),$this->pairs[$open]);
    }

    // Where the last value of a block begins.
    private function last(int $open): int
    {
        $close=$this->pairs[$open];
        for ($i=$from=$open+1; $i<$close; $i++) {
            if ($this->text($i)===';') $from=$i+1;
            if (isset($this->pairs[$i]) && $this->pairs[$i]>$i) {
                $isBlock=$this->text($i)==='{';
                $i=$this->pairs[$i];
                // The next statement follows the block of an if or a loop.
                if ($isBlock && $i+1<$close && in_array($this->text($from),['if','while','for','loop','match'],true) &&
                    !in_array($this->text($i+1),['.','?','else',';'],true)) $from=$i+1;
            }
        }
        return $from;
    }

    private function called(int $i, array $names, int $open): string
    {
        // Fn(&str) -> T is a type.
        if (preg_match('/^(Async)?Fn(Mut|Once)?$/D',end($names)) && !isset($this->functions[end($names)])) return '';
        $pieces=$this->pieces($open+1,$this->pairs[$open]);
        $given=array_map(fn($piece)=>$this->value(...$piece),$pieces);
        $some=array_values(array_unique(array_filter($given,static fn($type)=>$type!=='')));
        $type=$this->type($i);
        if ($type==='run') return $given[0] ?? '';
        if ($type==='expect') return 'Expectation';
        if ($type!=='' && $type!=='mod') return $type;
        // What the closures among them give, which is what they are for.
        $made=$this->made($pieces,$given);
        $name=end($names);
        // let find = |name| page.locator(name);
        if (count($names)===1 && ($found=$this->binding($name,$i))!==null) {
            $value=$this->bindings[$name][$found][3];
            if ($value===null) return $this->variable($name,$i)==='' ? '' : self::UNKNOWN;
            return $this->argument(...$value);
        }
        $name=$this->original($name);
        if (isset($this->functions[$name]) && (count($names)===1 || !in_array($name,self::WRAPPERS,true))) {
            if (isset($this->filling[$name]) || isset($this->generic[$name]) && $some) $this->fills($name,$pieces,$given);
            if ($this->functions[$name]!=='' || !isset($this->generic[$name]) || !$made) return $this->functions[$name];
            return count($made)===1 ? $made[0] : self::UNKNOWN;
        }
        if ($some) $this->fills($name,$pieces,$given);
        if (!$some && $made) return self::UNKNOWN;
        if (!$some || $name==='drop' || $name==='Err') return '';
        if (in_array($name,self::WRAPPERS,true)) return count($some)===1 ? $some[0] : self::UNKNOWN;
        // A struct of the adapter holds it, and its field says so.
        if (count($names)===1 && preg_match('/^[A-Z]/',$name)) {
            if (!$this->isPattern($open)) foreach ($given as $n=>$type) $this->holds((string)$n,$type,$name);
            return '';
        }
        if (in_array($names[0],['std','core','tokio','futures','futures_util','Box','Arc','Rc','Mutex','RefCell','Option','Result','size_of_val'],true)) return self::UNKNOWN;
        self::leave('a page in the arguments of '.implode('::',$names));
    }

    // What the method after the dot gives on a value of $type, or a reason to stay on Playwright.
    private function method(string $type, int $dot): string
    {
        $name=$this->text($dot+1);
        $open=$this->text($dot+2)==='::' ? $this->overGenerics($dot+3) : $dot+2;
        $close=$this->pairs[$open];
        $pieces=$this->pieces($open+1,$close);
        $isResult=$this->text($dot-1)==='await' && $this->text($dot-2)==='.';
        // A result has an ok, and what it holds here another one.
        $isSame=in_array($name,self::SAME,true) && !($name==='ok' && in_array($type,['Answer','Response'],true) && !$isResult) || $name==='context' && $pieces;
        if ($type!=='' && $isSame) return $type;
        if ($type!=='' && in_array($name,self::PLAIN,true)) return '';
        if ($type!=='' && in_array($name,['map','and_then','map_or','map_or_else','is_ok_and','is_some_and','then'],true)) {
            [$from,$to]=end($pieces) ?: [$open,$open];
            if (!$this->opensClosure($this->text($from)==='move' ? $from+1 : $from)) return $this->text($from)==='drop' ? '' : self::UNKNOWN;
            return $this->argument($from,$to);
        }
        if ($type==='') {
            if (in_array($name,['fold','try_fold'],true) && !isset($this->functions[$name]) && $pieces) return $this->value(...$pieces[0]);
            $types=array_map(fn($piece)=>$this->value(...$piece),$pieces);
            if (isset($this->filling[$name])) $this->fills($name,$pieces,$types);
            // A list and the like keep what they are given, and nothing says so afterwards.
            $given=isset($this->functions[$name]) ? [] : array_values(array_filter($types));
            if ($given && $name!=='unwrap_or') self::leave("a page in the arguments of $name");
            if ($given) return $given[0]===self::UNKNOWN ? '' : $given[0];
            if (isset($this->functions[$name])) return $this->functions[$name];
            // map(|name| page.locator(name)) and the like give what their closure does, and the others keep it.
            $made=in_array($name,self::ASKS,true) ? [] : $this->made($pieces,$types);
            if ($made && !in_array($name,self::GIVES,true)) self::leave("a page from the closure of $name");
            return count($made)>1 ? self::UNKNOWN : $made[0] ?? '';
        }
        if ($type===self::UNKNOWN) {
            self::leave("$name, on a value whose type the translator can't follow");
        }
        if ("$type.$name"==='TestApp.visit' && $this->isForPanel($dot)) return 'Page';
        $gives=self::METHODS[$type][$name] ?? $this->functions[$name] ?? self::leave((self::LABELS[$type] ?? $type).".$name");
        $at=self::SELECTORS["$type.$name"] ?? null;
        if ($at!==null && isset($pieces[$at]) && ($way=$this->selector(...$pieces[$at]))!==null) {
            // Playwright joins it to the one before, and some parts can't be the first.
            if (!BrowserSelectors::fits("$type.$name"==='Locator.locator' ? ['p >> ',...$way] : $way)) {
                self::leave('the selector '.implode('',array_map(static fn($part)=>is_int($part) ? '{}' : $part,$way)));
            }
        }
        if (in_array("$type.$name",self::WITHOUT_OPTIONS,true)) {
            [$from,$to]=end($pieces) ?: [$open,$open];
            if ($to!==$from+1 || $this->text($from)!=='None') self::leave(self::LABELS[$type].".$name with options");
        }
        return $gives;
    }

    // The selector that these words give, as BrowserSelectors has it: its texts and the values between them. Null when
    // they don't say it: the engine stops the test then, if it can't read what comes.
    private function selector(int $from, int $to, int $depth=0): ?array
    {
        while ($from<$to && $this->text($from)==='&') $from++;
        // "p".to_string() is the same text.
        while ($to-$from>4 && $this->text($to-1)===')' && $this->text($to-2)==='(' && $this->text($to-4)==='.' &&
            in_array($this->text($to-3),['to_string','to_owned','into','clone','as_str','as_ref'],true)) $to-=4;
        if ($this->text($from)==='(' && $this->pairs[$from]===$to-1) return $this->selector($from+1,$to-1,$depth);
        [$kind,$text]=$this->tokens[$from] ?? ['',''];
        if ($kind==='text' && $to===$from+1) return ($written=self::written($text))===null ? null : [$written];
        if ($text==='format' && $this->text($from+1)==='!' && $this->pairs[$from+2]===$to-1) {
            $first=$this->tokens[$from+3];
            if ($first[0]!=='text' || ($written=self::written($first[1]))===null) return null;
            $way=[];
            foreach (preg_split('/(\{\{|\}\}|\{[^{}]*\})/',$written,-1,PREG_SPLIT_DELIM_CAPTURE|PREG_SPLIT_NO_EMPTY) as $part) {
                $way[]=match (true) {
                    $part==='{{'=>'{', $part==='}}'=>'}', $part[0]!=='{'=>$part,
                    str_ends_with($part,'?}')=>BrowserSelectors::QUOTED, default=>BrowserSelectors::TEXT,
                };
            }
            return $way;
        }
        if ($text==='concat' && $this->text($from+1)==='!' && $this->pairs[$from+2]===$to-1) {
            $ways=[];
            foreach ($this->pieces($from+3,$to-1) as [$at,$end]) {
                $isPlain=$end===$at+1 && preg_match('/^(\d+|true|false)$/D',$this->text($at));
                $ways[]=$isPlain ? [$this->text($at)] : $this->selector($at,$end,$depth) ?? [BrowserSelectors::TEXT];
            }
            return array_merge(...$ways);
        }
        // const FORM: &str = "form"; or a let, but not one that changes nor a parameter.
        if ($kind!=='name' || $to!==$from+1 || $depth>3 || ($found=$this->binding($text,$from))===null) return null;
        [$start,,,$value,$isFixed]=$this->bindings[$text][$found];
        $isAlone=$start>=0 || count(array_filter($this->bindings[$text],static fn($one)=>$one[0]<0))===1;
        return $value && $isFixed && $isAlone ? $this->selector(...$value,depth: $depth+1) : null;
    }

    // The content of a string, or null when it is one of bytes.
    private static function written(string $text): ?string
    {
        if (preg_match('/^r(#*)"(.*)"\1$/Ds',$text,$raw)) return $raw[2];
        return str_starts_with($text,'"') ? preg_replace_callback('/\\\\(u\{([0-9a-fA-F]+)\}|x([0-9a-fA-F]{2})|\n\s*|.)/s',static fn($e)=>match (true) {
            ($e[2] ?? '')!=='' || ($e[3] ?? '')!==''=>mb_chr(hexdec(($e[3] ?? '') ?: $e[2])), $e[1][0]==="\n"=>'', $e[1]==='n'=>"\n", $e[1]==='t'=>"\t", $e[1]==='r'=>"\r", $e[1]==='0'=>"\0", default=>$e[1],
        },substr($text,1,-1)) : null;
    }

    // prepare_panel_admin opens a tab of its own. Only a page kept for the next test calls it, which stays on
    // Playwright, so its copy has to compile and never runs, unless the adapter calls it too.
    private function isForPanel(int $at): bool
    {
        if ($this->panel===null || $at<$this->panel[0] || $at>$this->panel[1]) return false;
        return count(array_filter($this->tokens,static fn($word)=>$word[1]==='prepare_panel_admin'))===1;
    }

    // Look at every method, and at every field of a value of the browser.
    private function check(): void
    {
        // The words of #[allow(dead_code)] and the like are no calls, nor is what a type says that it has.
        $words=[];
        foreach ($this->tokens as $i=>[$kind,$text]) {
            $open=$this->text($i+1)==='!' ? $i+2 : $i+1;
            if ($kind==='sign' && $text==='#' && $this->text($open)==='[') $words+=array_fill_keys(range($i,$this->pairs[$open]),true);
            if (!in_array($text,['struct','enum'],true) || !$this->isName($i+1)) continue;
            $open=$this->find(['{','(',';'],$this->overGenerics($i+2),count($this->tokens));
            if ($open!==null && $this->text($open)!==';') $words+=array_fill_keys(range($i,$this->pairs[$open]),true);
        }
        foreach ($this->tokens as $i=>[$kind,$text]) {
            if ($text!=='.' || $kind!=='sign' || $this->text($i+1)==='await') continue;
            $type=$this->value($this->start($i),$i);
            $after=$this->text($i+2)==='::' ? $this->overGenerics($i+3) : $i+2;
            if ($this->text($after)==='(') $this->method($type,$i);
            elseif ($type!=='' && !isset($this->fields[$this->text($i+1)])) self::leave('the field '.$this->text($i+1).' of '.(self::LABELS[$type] ?? 'a value of the browser'));
        }
        // A page that goes to a function of another crate, or to a macro that is given one.
        foreach ($this->tokens as $i=>[$kind,$text]) {
            if (isset($words[$i])) continue;
            if ($kind==='name' && $this->beginsPath($i) || $text===self::DIRECT) {
                $last=$i;
                while ($this->text($last+1)==='::' && $this->isName($last+2)) $last+=2;
                $open=$this->text($last+1)==='::' ? $this->overGenerics($last+2) : $last+1;
                $before=$this->text($i-1);
                if ($this->text($open)==='(' && $before!=='fn' && $before!=='.' && !in_array($text,['if','while','match','return','in','pub','for','let','move','else','await','impl','as','where','dyn'],true)) {
                    $this->first($i,$this->pairs[$open]+1);
                }
                // Slot { value: page }, or Slot { value }.
                if ($this->text($open)!=='{' || !preg_match('/^[A-Z]/',$this->text($last)) || $before==='->' || isset($this->bodies[$open]) || $this->isPattern($open)) continue;
                foreach ($this->pieces($open+1,$this->pairs[$open]) as [$from,$to]) {
                    $isShort=$to===$from+1;
                    if (!$this->isName($from) || !$isShort && $this->text($from+1)!==':') continue;
                    $this->holds($this->text($from),$this->value($isShort ? $from : $from+2,$to),$this->text($last));
                }
            }
        }
    }
}

final class RoleAdapterGap extends RuntimeException {}
