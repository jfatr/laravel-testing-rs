<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Database\Eloquent\Model;

// The rows of `Issue::factory()->...->create()`, made by the process of `[data]` (unit/data.rs) on this
// process's own connection to PostgreSQL. What Rust can't make, or a case where it would not be the same,
// stays with PHP: create() answers null.
// A step that stays with PHP, for this reason. Never what the application throws.
final class NeedsPhp extends \RuntimeException {}

final class RustData
{
    private const LISTENS = '/::(?:creating|created|saving|saved|observe|withoutEvents|flushEventListeners|unsetEventDispatcher|listen)\(|\bEvent::|DB::(?:enableQueryLog|listen)|expectsDatabaseQueryCount/';
    /** The factories that the test keeps: their code and its values. */
    private static ?\WeakMap $later = null;
    /** @var resource|\Socket|null */
    private static $socket = null;
    /** The process that opened the socket for SQLite. */
    private static ?int $process = null;
    private static ?\PDO $lent = null;
    private static bool $off = false;
    /** Steps that Rust refused: their code => the reason. */
    private static array $php = [];
    /** The models that nothing heard when Rust read the application, and how many listeners the queries had. */
    private static array $silent = [];
    /** Whether PHP ran an event in this exchange: doing the step again would run it twice. */
    private static bool $heard = false;
    /** The model that the step makes, and what it gives to each of its columns. */
    private static ?string $class = null;
    private static array $sent = [];
    /** Whether the case changed what the models do when they are saved. */
    private static ?object $changed = null;

    /**
     * What PHP answered of the step already stays in $code and $args, for the one that goes on in PHP.
     *
     * @return array{mixed}|null
     */
    public static function create(string &$code, array &$args, bool $strict): ?array
    {
        $step = $code;
        if (self::$off) return null;
        // From here on the case hears its models itself, or stops hearing them.
        if (preg_match(self::LISTENS,$code)) {
            self::heard();
            return null;
        }
        if (!preg_match('/^\\\\?([\w\\\\]+)::factory\(.*->(?:create|createOne|createMany)\([^()]*(?:\([^()]*\)[^()]*)*\)$/s',$code,$match)) return null;
        $path = getenv('LARAVEL_TESTING_RS_DATA');
        if (!$path) {
            self::$off = true;
            return null;
        }
        if (self::$changed===app()) return null;
        if (isset(self::$php[$step])) return self::refuse($step,self::$php[$step],false);
        $why = null;
        $connection = self::connection($match[1],$why);
        if (!$connection) return self::refuse($step,$why,false);
        if ($connection instanceof \Illuminate\Database\SQLiteConnection) {
            return self::refuse($step,'needs PHP (SQLite factories use Laravel to write their rows)',false);
        }
        if ($why = self::scoped($code,$match[1])) return self::refuse($step,$why,false);
        if (self::$lent!==$connection->getPdo() && !self::lend($connection,$path)) return null;
        if ($why = self::listened()) return self::refuse($step,$why,false);
        [$code,$args] = self::called($code,array_values($args),$strict);
        try {
            [$code,$args] = self::states($code,$args,$strict);
            if ($valued = isset(self::$valued[$step])) [$code,$args] = self::values($code,$args,$strict);
            do {
                [$told,$given] = self::told($code,$args);
                self::$class = $match[1];
                $answer = self::exchange($connection,$path,20,[$told,$given]);
                if ($answer===null) return null;
                // Rust said a state that it does not have: PHP says what the state gives, and Rust makes the row.
                $again = false;
                if (preg_match('/the factory of (\w+) in Rust has no state (\w+)/',$answer['php'] ?? '',$no) && !isset(self::$unknown[$no[1]][$no[2]])) {
                    self::$unknown[$no[1]][$no[2]] = true;
                    $before = $code;
                    [$code,$args] = self::states($code,$args,$strict);
                    $again = $code!==$before;
                }
                // A value that it does not know how to make, such as Str::slug($name), is one that PHP gives.
                elseif (!$valued && self::cannot($answer['php'] ?? '')) {
                    $valued = self::$valued[$step] = true;
                    $before = $code;
                    [$code,$args] = self::values($code,$args,$strict);
                    $again = $code!==$before;
                }
            } while ($again);
        } catch (NeedsPhp $value) {
            return self::refuse($step,$value->getMessage(),false);
        }
        if (isset($answer['php'])) {
            // PHP would run the events of the row again, only to hear the same of PostgreSQL.
            if (self::$heard && in_array($answer['state'] ?? '',['23503','23505','23514','23P01'],true)) throw self::denied($connection,$step,$answer);
            return self::refuse($step,$answer['php'],self::cannot($answer['php']));
        }
        self::note('rust',$step,'');
        $made = [self::in($answer['value'])];
        self::$sent = [];
        return $made;
    }

    /**
     * The code of a step with the factories inside of it, such as the one of `$this->user = User::factory()->create()`,
     * as steps of their own: rowsMade() makes the rows of each when PHP gets there.
     *
     * @param bool $whole whether the code is one factory that Rust refused already
     */
    public static function inside(string $php, bool $strict, bool $whole): string
    {
        if (!str_contains($php,'::factory(')) return $php;
        return self::steps(self::tokens($php),$strict,$whole,false);
    }

    /**
     * A step of a browser test, which Rust asks for by its number: its code, with what makes rows or asks about them
     * as steps that Rust can do. A factory that the test keeps in a variable makes its rows in a later step.
     */
    public static function binding(string $php, bool $strict): string
    {
        // Its last argument is always there.
        if ($php==='databaseHas($args[0],$args[1],$args[2])') return 'testingStep(2,$args)';
        if ($php==='databaseQuery($args[0],$args[1])->count()') return 'testingStep(3,$args)';
        if (preg_match(self::LISTENS,$php)) return '\PestRustUnit\rowsHeard(static fn()=>'.$php.')';
        if (!preg_match('/::factory\(|->create(?:One|Many)?\(|->(?:count|exists|doesntExist|value|sum|max|min)\(/',$php)) return $php;
        $tokens = self::joined(self::tokens($php));
        $code = self::text($tokens);
        [$asked,$values] = self::marked($tokens) ?? ['',[]];
        if (self::asks($asked))
            return '\PestRustUnit\rowsOf(20,['.var_export($asked,true).','.($strict ? 'true' : 'false').($values ? ','.implode(',',$values) : '').'],static fn()=>'.$code.')';
        return self::steps($tokens,$strict,false,!str_contains($php,'new class'));
    }

    /** The classes of the tests, such as the TestCase, give the rows that their methods make to Rust as they are loaded. */
    public static function helpers(string $root): void
    {
        $loader = require_once $root.'/vendor/autoload.php';
        $loader = $loader instanceof \Composer\Autoload\ClassLoader ? $loader : array_values(\Composer\Autoload\ClassLoader::getRegisteredLoaders())[0];
        $tests = realpath($root).'/tests/';
        spl_autoload_register(static function (string $class) use ($loader,$tests): void {
            $file = $loader->findFile($class);
            if (!$file || !($file = realpath($file)) || !str_starts_with($file,$tests)) return;
            $source = (string)file_get_contents($file);
            if (!str_contains($source,'::factory(') || ($code = self::declared($source))===$source) return;
            require_once __DIR__.'/patched.php';
            PatchedSource::load($file,$code);
        },true,true);
    }

    /** A file of classes, whose factories are steps for Rust, on the same lines. */
    public static function declared(string $source): string
    {
        $tokens = \PhpToken::tokenize($source);
        [$namespace,$uses,$depth,$strict] = ['',[],0,false];
        for ($i = 0; $token = $tokens[$i] ?? null; $i++) {
            if ($token->text==='{' || $token->is([T_CURLY_OPEN,T_DOLLAR_OPEN_CURLY_BRACES])) $depth++;
            elseif ($token->text==='}') $depth--;
            if ($depth || !$token->is([T_NAMESPACE,T_USE,T_DECLARE])) continue;
            for ($end = $i, $words = []; !in_array($tokens[++$end]->text ?? ';',[';','{'],true);) if (!$tokens[$end]->isIgnorable()) $words[] = $tokens[$end]->text;
            if ($token->is(T_DECLARE)) $strict = $strict || implode('',$words)==='(strict_types=1)';
            // One namespace for a file, without groups, functions or constants among its names.
            elseif ($tokens[$end]->text==='{') return $source;
            elseif ($token->is(T_NAMESPACE)) $namespace = '\\'.$words[0];
            elseif (!in_array($words[0],['function','const'],true)) foreach (explode(',',implode(' ',$words)) as $one) {
                [$name,$short] = [...explode(' as ',trim($one)),null];
                $uses[strtolower($short ?? substr(strrchr('\\'.$name,'\\'),1))] = '\\'.ltrim($name,'\\');
            }
            $i = $end;
        }
        $full = static function (string $name) use ($namespace,$uses): string {
            [$first,$rest] = [...explode('\\',$name,2),null];
            return ($uses[strtolower($first)] ?? "$namespace\\$first").($rest===null ? '' : "\\$rest");
        };
        $out = '';
        for ($i = 0; $token = $tokens[$i] ?? null; $i++) {
            $made = $token->is([T_STRING,T_NAME_QUALIFIED,T_NAME_FULLY_QUALIFIED]) && ($tokens[$i+1] ?? null)?->text==='::' && $tokens[$i+2]->text==='factory' && !in_array($token->text,['self','static','parent'],true) ? self::named($tokens,$i,$full) : null;
            if (!$made) {
                $out .= $token->text;
                continue;
            }
            [$end,$code,$values] = $made;
            $own = self::text(array_slice($tokens,$i,$end-$i));
            $out .= '\PestRustUnit\RustData::made('.var_export($code,true).',['.implode(',',$values).'],'.($strict ? 'true' : 'false').',fn()=>'.$own.')';
            $i = $end-1;
        }
        return $out;
    }

    /** chain() for the code of a class: with whole names, and its properties as values. */
    private static function named(array $tokens, int $from, \Closure $full): ?array
    {
        // Until the end of the statement, or of what has it as an argument.
        [$part,$ends,$depth] = [[],[],0];
        for ($i = $from; $token = $tokens[$i] ?? null; $i++) {
            if (in_array($token->text,['(','[','{'],true)) $depth++;
            if (in_array($token->text,[')',']','}'],true) && --$depth<0 || $depth===0 && in_array($token->text,[';',','],true)) break;
            $next = $tokens[$i+1] ?? null;
            $before = $part ? end($part)->text : '';
            if ($token->is(T_WHITESPACE)) $one = new \PhpToken(T_WHITESPACE,' ');
            elseif ($token->is([T_STRING,T_NAME_QUALIFIED]) && $next?->text==='::' && !in_array($before,['->','?->','::'],true)) {
                if (in_array($token->text,['self','static','parent'],true)) return null;
                $one = new \PhpToken(T_NAME_FULLY_QUALIFIED,$full($token->text));
            } elseif ($token->is(T_STRING) && $next?->text==='(' && !in_array($before,['->','?->','::'],true)) {
                if (!function_exists($token->text)) return null;
                $one = new \PhpToken(T_NAME_FULLY_QUALIFIED,'\\'.$token->text);
            } elseif ($token->is(T_STRING) && !in_array($before,['->','?->','::'],true) && !in_array(strtolower($token->text),['true','false','null'],true) && $next?->text!==':') return null;
            elseif ($token->text==='$this') {
                // A method of the test case is PHP's.
                if ($next?->text!=='->' || !$tokens[$i+2]->is(T_STRING) || ($tokens[$i+3] ?? null)?->text==='(') return null;
                $one = new \PhpToken(T_VARIABLE,'$this->'.$tokens[$i+2]->text);
                $i += 2;
            } else $one = $token;
            $part[] = $one;
            $ends[] = $i+1;
        }
        $made = self::chain($part,0,false);
        return $made && $made[3] ? [$ends[$made[0]-1],$made[1],$made[2]] : null;
    }

    /** rowsMade(), when a case has it: a class of the tests can make rows before. */
    public static function made(string $code, array $args, bool $strict, \Closure $php): mixed
    {
        return function_exists('PestRustUnit\\rowsMade') ? rowsMade($code,$args,$strict,$php) : $php();
    }

    /** @return list<\PhpToken> */
    private static function tokens(string $php): array
    {
        return array_slice(\PhpToken::tokenize('<?php '.$php),1);
    }

    /** @param list<\PhpToken|string> $tokens */
    private static function text(array $tokens): string
    {
        return implode('',array_map(strval(...),$tokens));
    }

    // The marks of a step's values as variables, which PHP reads as tokens, and back.
    private static function variables(string $code): string
    {
        return str_replace(["\1","\2"],['$_1','$_2'],$code);
    }

    private static function marks(string $php): string
    {
        return str_replace(['$_1','$_2'],["\1","\2"],$php);
    }

    /** The lines of the file with a function, or nothing for one of PHP itself. */
    private static function lines(\ReflectionFunctionAbstract $function): string
    {
        $file = $function->getFileName();
        return $file ? implode('',array_slice(file($file),$function->getStartLine()-1,$function->getEndLine()-$function->getStartLine()+1)) : '';
    }

    /** `(Issue::factory()->open())->create()` without the parentheses, which change nothing. */
    private static function joined(array $tokens): array
    {
        for ($i = 0; $i<count($tokens); $i++) {
            if ($tokens[$i]->text!=='(' || !($tokens[$i+1] ?? null)?->is(T_NAME_FULLY_QUALIFIED) || ($tokens[$i+2] ?? null)?->text!=='::'
                || ($tokens[$i-1] ?? null)?->is([T_STRING,T_VARIABLE,T_NAME_FULLY_QUALIFIED,T_FN,T_FUNCTION,T_STATIC,T_MATCH,T_ISSET,T_EMPTY,')',']','}'])) continue;
            $depth = 0;
            for ($end = $i+1; $token = $tokens[$end] ?? null; $end++) {
                if (in_array($token->text,['(','[','{'],true)) $depth++;
                elseif (in_array($token->text,[')',']','}'],true) && --$depth<0) break;
                elseif ($depth===0 && !self::links($token)) continue 2;
            }
            if (($tokens[$end+1] ?? null)?->text!=='->') continue;
            unset($tokens[$i],$tokens[$end]);
            $tokens = array_values($tokens);
            $i--;
        }
        return $tokens;
    }

    /** Whether a chain of calls goes on with this, outside of the arguments. */
    private static function links(\PhpToken $token): bool
    {
        return $token->is([T_NAME_FULLY_QUALIFIED,T_STRING,T_WHITESPACE]) || in_array($token->text,['::','->','?->','(',')'],true);
    }

    /** The code with a mark for each of its values, and the values. None for what has variables of its own. */
    private static function marked(array $tokens): ?array
    {
        [$code,$values] = ['',[]];
        for ($i = 0; $token = $tokens[$i] ?? null; $i++) {
            if ($token->is(T_VARIABLE)) {
                if ($token->text!=='$args' || ($tokens[$i+1] ?? null)?->text!=='[' || !$tokens[$i+2]->is(T_LNUMBER)) return null;
                $values[] = '$args['.$tokens[$i+2]->text.']';
                $code .= "\1";
                $i += 3;
            } elseif ($token->text==='context' && ($tokens[$i+1] ?? null)?->text==='(') {
                $code .= "\2";
                $i += 2;
            } else $code .= $token->text;
        }
        return [$code,$values];
    }

    /** @param bool $kept whether a factory that makes nothing yet can make its rows in another step */
    private static function steps(array $tokens, bool $strict, bool $whole, bool $kept): string
    {
        $out = '';
        for ($i = 0; $i<count($tokens); $i++) {
            if (!$whole && $made = self::chain($tokens,$i,$kept)) {
                [$end,$code,$values,$makes] = $made;
                $own = array_slice($tokens,$i,$end-$i);
                $php = self::steps($own,$strict,true,$kept);
                $out .= $makes ? '\PestRustUnit\rowsMade('.var_export($code,true).',['.implode(',',$values).'],'.($strict ? 'true' : 'false').',static fn()=>'.$php.')'
                    : '\PestRustUnit\rowsLater('.var_export($code,true).',['.implode(',',$values).'],'.$php.')';
                $i = $end-1;
                continue;
            }
            if ($tokens[$i]->text==='factory' || $kept && $whole && $tokens[$i]->text==='->') $whole = false;
            $out .= $tokens[$i]->text;
        }
        return $out;
    }

    /** Remembers the code of a factory: Rust makes its rows when a later step says create(). */
    public static function later(string $code, array $args, object $factory): void
    {
        self::$later ??= new \WeakMap;
        self::$later[$factory] = [$code,$args];
    }

    /** The factory of `$factory->create(...)` with its own code. Null for another object, such as a relation. */
    public static function kept(string $code, array $args): ?array
    {
        if (!is_object($args[0]) || !isset(self::$later[$args[0]])) return null;
        [$own,$given] = self::$later[$args[0]];
        return [$own.substr($code,1),[...$given,...array_slice($args,1)]];
    }

    /** The application or the test hears the models from here on. */
    public static function heard(): void
    {
        self::$changed = app();
    }

    /**
     * The functions and methods, in lower case, that take their arguments by value: another one could change a
     * variable that it gets by reference. The same as BY_VALUE of src/source.rs.
     */
    private const BY_VALUE = ['create','createone','createmany','for','has','hasattached','state','count','recycle','sequence',
        'factory','make','raw','json_encode','implode','sprintf','str','strtolower','strtoupper','ucfirst',
        'trim','substr','round','bcrypt','now','array','in_array','array_merge','array_keys','array_values',
        'array_map','from','tryfrom','parse','lower','upper','slug'];

    /**
     * The factory that starts at this token: where it ends, its code with a mark for each value, the values, and
     * whether it makes its rows.
     *
     * @param list<\PhpToken> $tokens
     * @return array{int, string, list<string>, bool}|null
     */
    private static function chain(array $tokens, int $from, bool $kept): ?array
    {
        $isKept = $kept && $tokens[$from]->text==='$args' && ($tokens[$from+1] ?? null)?->text==='[' && ($tokens[$from+4] ?? null)?->text==='->' && ($tokens[$from-1] ?? null)?->is(['&',T_ELLIPSIS])!==true;
        if (!$isKept && (!$tokens[$from]->is(T_NAME_FULLY_QUALIFIED) || ($tokens[$from+1] ?? null)?->text!=='::' || $tokens[$from+2]->text!=='factory')) return null;
        [$code,$values,$depth,$method,$again,$open,$called] = ['',[],0,'',true,[],''];
        for ($i = $from; $token = $tokens[$i] ?? null; $i++) {
            $text = $token->text;
            if ($token->is([T_FN,T_FUNCTION,T_MATCH,T_NEW,T_STATIC,T_YIELD,T_INC,T_DEC,T_COMMENT,T_DOC_COMMENT,T_START_HEREDOC,T_AMPERSAND_FOLLOWED_BY_VAR_OR_VARARG,T_AMPERSAND_NOT_FOLLOWED_BY_VAR_OR_VARARG,T_COALESCE,T_ISSET,T_EMPTY,'"','`','='])
                || $token->is(T_STRING) && in_array(strtolower($text),['self','parent','compact','func_get_args','func_get_arg','func_num_args','get_defined_vars'],true) || !$kept && $text==='$this' || strlen($text)>1 && str_ends_with($text,'=') && !in_array($text,['==','===','!=','!==','<=','>='],true)) return null;
            if ($depth===0 && !self::links($token) && !($isKept && $i===$from)) return null;
            if ($depth===0 && $token->is(T_STRING)) $method = $text;
            // What another call gives can be another value the next time, and so can a sequence.
            elseif ($token->is([T_STRING,T_NAME_FULLY_QUALIFIED]) && !in_array($text,['factory','context','count','for','has','state','recycle'],true) && ($tokens[$i+1] ?? null)?->text==='(') $again = false;
            if (stripos($text,'sequence')!==false) $again = false;
            // The closure of a step has the test in $this, as context() gives it.
            if ($text==='$this') {
                $code .= "\2";
                continue;
            }
            if ($token->is(T_VARIABLE)) {
                if ($text==='$args' && $tokens[$i+1]->text==='[') {
                    $text .= '['.$tokens[$i+2]->text.']';
                    $i += 3;
                }
                if (!$kept && end($open)) return null;
                $values[] = $text;
                $code .= "\1";
                $called = null;
                continue;
            }
            // The test of an adapter.
            if ($text==='context' && ($tokens[$i+1] ?? null)?->text==='(' && $tokens[$i+2]->text===')') {
                $code .= "\2";
                $i += 2;
                continue;
            }
            $code .= $text;
            // Whether the function of each open parenthesis can change a variable; parentheses alone are of the call around them.
            if ($text==='(') $open[] = $called===null || ($called==='' ? (bool)end($open) : !in_array($called,self::BY_VALUE,true));
            elseif ($text==='[' || $text==='{') $open[] = false;
            elseif ($text===')' || $text===']' || $text==='}') array_pop($open);
            if (!$token->is(T_WHITESPACE)) $called = match (true) {
                $token->is([T_STRING,T_ARRAY,T_NAME_FULLY_QUALIFIED,T_NAME_QUALIFIED,T_NAME_RELATIVE])=>strtolower(substr(strrchr('\\'.$text,'\\'),1)),
                $token->is(T_CONSTANT_ENCAPSED_STRING), in_array($text,[')',']','}'],true)=>null,
                default=>'',
            };
            if (in_array($text,['(','[','{'],true)) $depth++;
            if (!in_array($text,[')',']','}'],true) || --$depth>0) continue;
            if ($depth<0) return null;
            if (in_array($method,['create','createOne','createMany'],true)) return [$i+1,$code,$values,true];
            for ($next = $i+1; ($tokens[$next] ?? null)?->is(T_WHITESPACE);) $next++;
            // What the test itself has can change before the rows are made.
            if (($tokens[$next] ?? null)?->text!=='->') return $kept && !$isKept && $again && !str_contains($code,"\2") ? [$i+1,$code,$values,false] : null;
        }
        return null;
    }

    /** Asks Rust for a step, and runs in PHP the events that it says meanwhile. */
    private static function exchange(\Illuminate\Database\PostgresConnection $connection, string $path, int $step, array $args): ?array
    {
        [self::$held,self::$sent,self::$heard] = [[],[],false];
        self::$reading = $step!==20 || self::asks($args[0]);
        // The code of a step says the column of each of its values.
        $values = array_map(self::out(...),array_values($args));
        if ($step===20 && !self::$reading) {
            [$places,$literals] = self::places($args[0],array_values($args[1]));
            self::$sent = [];
            $values[1] = ['array'=>array_map(static fn($at,$one)=>[$at,self::out($one,...($places[$at] ?? [null,false]))],array_keys($args[1]),$args[1])];
            foreach ($literals as [$column,$number]) self::$sent[$column][] = [$number,$number];
        }
        if (self::$lent!==$connection->getPdo() && !self::lend($connection,$path)) return null;
        $now = \Carbon\Carbon::hasTestNow() ? now()->utc()->format('Y-m-d\TH:i:s.u\Z') : null;
        [self::$pending,self::$made,self::$thrown] = [[],[],null];
        for ($answer = self::ask(['step'=>$step,'args'=>$values,'now'=>$now]); isset($answer['event']); $answer = self::ask($told)) {
            // Rust tries a step that it does not know yet, to see whether it can make all of it: no event happens.
            $isReal = !isset($answer['rehearse']);
            if ($isReal && in_array($answer['event'],['making','before','after'],true)) self::$heard = true;
            try {
                self::executed($connection,$answer['inserted'] ?? []);
                $columns = self::columns($answer['columns']);
                $told = match ($answer['event']) {
                    'making'=>$isReal ? self::making($answer['class'],$columns) : ['columns'=>['array'=>[]]],
                    'before'=>self::before($answer['class'],$columns,$isReal),
                    'after'=>$isReal ? self::after($answer['class'],$columns) : ['columns'=>['array'=>[]]],
                    'set'=>self::set($answer['class'],$columns),
                    'password'=>self::password($answer['class'],$columns['password']),
                };
            } catch (\Throwable $e) {
                if (!$e instanceof NeedsPhp) self::$thrown = $e;
                $told = ['error'=>$e instanceof NeedsPhp ? 'needs PHP ('.$e->getMessage().')' : mb_scrub($e->getMessage())];
            }
            // Rust waits for an answer, whatever the event gave.
            if (json_encode($told)===false) $told = ['error'=>'needs PHP (an event gives a value that is not text)'];
        }
        // What an event throws is what create() throws.
        if (self::$thrown) throw self::$thrown;
        self::executed($connection,$answer['inserted'] ?? []);
        return $answer;
    }

    /**
     * What a question about the rows gives, such as the one of assertDatabaseHas(): Rust asks it too.
     *
     * @return array{mixed}|null
     */
    public static function read(int $step, array $args): ?array
    {
        $path = getenv('LARAVEL_TESTING_RS_DATA');
        if (self::$off || !$path || self::$changed===app()) return null;
        $name = ['','','assertDatabaseHas','assertDatabaseCount','assertModelExists'][$step] ?? $args[0];
        if (isset(self::$php[$name])) return self::refuse($name,self::$php[$name],false,'reads');
        $why = null;
        $model = is_string($args[0]) && !is_subclass_of($args[0],Model::class) ? null : $args[0];
        if ($step===20) {
            if (!preg_match('/^\\\\?([\w\\\\]+)::/',$args[0],$class) || !is_subclass_of($class[1],Model::class)) return null;
            $model = $class[1];
            // value() reads the column through the model: a cast or an accessor of PHP gives what it gives.
            if (preg_match('/->value\(\s*(?:(\x01)|[\'"](\w+)[\'"])\s*\)$/',$args[0],$column)) {
                $key = ($column[1] ?? '')!=='' ? end($args) : $column[2];
                $row = new $model;
                if (is_string($key) && (!str_starts_with((string)(new \ReflectionMethod($row,'getAttributeValue'))->getFileName(),self::framework()) || $row->hasCast($key) || $row->hasGetMutator($key) || $row->hasAttributeGetMutator($key))) return self::refuse($name,'value() of a column with a cast',false,'reads');
            }
        }
        $connection = self::connection($model,$why);
        if (!$connection) return self::refuse($name,$why,false,'reads');
        if ($connection instanceof \Illuminate\Database\SQLiteConnection) {
            return self::readSqlite($connection,$path,$name,$step,$args);
        }
        if ($connection->getTablePrefix()!=='') return self::refuse($name,'its tables have a prefix',false,'reads');
        if ($step===20 && $why = self::scoped($args[0])) return self::refuse($name,$why,false,'reads');
        try {
            if ($step===20) {
                [$code,$given] = self::told($args[0],array_slice($args,2));
                $args = [$code,$given];
            } else foreach ($args as &$one) if (is_array($one)) foreach ($one as $column=>$value) $one[$column] = self::column($value);
            unset($one);
            $answer = self::exchange($connection,$path,$step,$args);
        } catch (NeedsPhp $value) {
            return self::refuse($name,$value->getMessage(),false,'reads');
        }
        if ($answer===null) return null;
        if (isset($answer['php'])) return self::refuse($name,$answer['php'],$step===20 && self::cannot($answer['php']),'reads');
        self::note('rust',$name,'','reads');
        return [self::in($answer['value'])];
    }

    /** Prepare the SQL in Rust, then use Laravel's write PDO and binding rules for the query. */
    private static function readSqlite(\Illuminate\Database\SQLiteConnection $connection, string $path, string $name, int $step, array $args): ?array
    {
        $refuse = static fn(string $why) => self::refuse($name,"needs PHP ($why)",false,'reads');
        if (!in_array($step,[2,3],true) || !is_string($args[0]) || is_subclass_of($args[0],Model::class)) {
            return $refuse('SQLite data supports assertions on plain tables');
        }
        if (end($args)!==null) return $refuse('the database assertion names a connection');
        if ($connection->pretending() || $connection->getQueryGrammar()::class!==\Illuminate\Database\Query\Grammars\SQLiteGrammar::class) {
            return $refuse('the case replaces SQLite query execution or grammar');
        }
        $columns = $bindings = [];
        foreach (($step===2 ? $args[1] : []) as $column=>$value) {
            if (!is_string($column) || ($value!==null && !is_scalar($value))) {
                return $refuse('SQLite predicate needs Laravel query bindings');
            }
            $columns[] = [$column,$value===null];
            if ($value!==null) $bindings[] = $value;
        }
        $pdo = $connection->getPdo();
        if (!$pdo instanceof \PDO || $pdo->getAttribute(\PDO::ATTR_DRIVER_NAME)!=='sqlite' || !$pdo->inTransaction()) {
            return $refuse('the SQLite write PDO has no active case transaction');
        }
        if ($why = self::connectSqlite($path)) return $refuse($why);
        try {
            $answer = self::ask(['step'=>$step,'table'=>$args[0],'prefix'=>$connection->getTablePrefix(),'columns'=>$columns],1024*1024);
        } catch (NeedsPhp $why) {
            return $refuse($why->getMessage());
        }
        if (isset($answer['php'])) return self::refuse($name,$answer['php'],false,'reads');
        // This is the same PDO as Laravel uses for reads inside the transaction. Preserve its exceptions and events.
        $result = (array)$connection->selectOne($answer['query'],$bindings,false);
        $value = $step===3 ? (int)array_change_key_case($result)['aggregate'] : (bool)$result['exists'];
        self::note('rust',$name,'','reads');
        return [$value];
    }

    /** Opens the socket of this process. Returns why it can't. A fork has the one of its parent, whose answers would mix. */
    private static function connectSqlite(string $path): ?string
    {
        if (self::$socket && self::$process===getmypid()) return null;
        self::close();
        if (!function_exists('socket_create')) return 'SQLite data requires the PHP sockets extension';
        $socket = socket_create(AF_UNIX,SOCK_STREAM,0);
        if (!$socket) return 'could not open a socket for the SQLite data process';
        if (!@socket_connect($socket,$path)) {
            socket_close($socket);
            return 'the SQLite data process did not answer';
        }
        [self::$socket,self::$process] = [$socket,getmypid()];
        return null;
    }

    /**
     * The column of each value of a step, and whether it is inside of the array that the column stores. And the
     * numbers that the step itself gives to a column.
     *
     * @return array{list<array{?string, bool}>, list<array{string, int|float}>}
     */
    private static function places(string $code, array $values): array
    {
        [$places,$literals,$open,$key] = [[],[],[],null];
        $tokens = array_values(array_filter(self::tokens(self::variables($code)),static fn(\PhpToken $token): bool => !$token->is(T_WHITESPACE)));
        foreach ($tokens as $at=>$token) {
            $own = count($open)>0 ? end($open) : null;
            if ($token->text==='[' || $token->text==='(') {
                // The one of `'meta' => [` is the column of all that is inside.
                $open[] = $token->text==='[' ? [$key ?? $own[0] ?? null] : [null];
                $key = null;
            } elseif ($token->text===']' || $token->text===')') {
                array_pop($open);
                $key = null;
            } elseif ($token->is(T_CONSTANT_ENCAPSED_STRING) && ($tokens[$at+1] ?? null)?->is(T_DOUBLE_ARROW)) $key = substr($token->text,1,-1);
            elseif ($token->text===',') $key = null;
            elseif ($token->text==='$_1' && ($tokens[$at+1] ?? null)?->is(T_DOUBLE_ARROW)) {
                $name = $values[count($places)] ?? null;
                $places[] = [null,false];
                $key = is_string($name) ? $name : null;
            } elseif ($token->text==='$_1') {
                $outer = $own[0] ?? null;
                $places[] = $outer!==null ? [$outer,true] : [in_array(($tokens[$at+1] ?? null)?->text,[',',']'],true) && ($tokens[$at-1] ?? null)?->is(T_DOUBLE_ARROW) ? $key : null,false];
            } elseif ($token->is([T_LNUMBER,T_DNUMBER]) && $key!==null && ($own[0] ?? null)===null && $tokens[$at-1]->is(T_DOUBLE_ARROW) && in_array(($tokens[$at+1] ?? null)?->text,[',',']'],true)) {
                $literals[] = [$key,$token->is(T_LNUMBER) ? intval(str_replace('_','',$token->text),0) : (float)$token->text];
            }
        }
        return [$places,$literals];
    }

    /** Whether a step is a question about the rows of a model, with an answer that is no object. */
    public static function asks(string $code): bool
    {
        return preg_match('/^\\\\?[\w\\\\]+::(?:(?!factory\b)\w+\(.*?->)?(?:count|exists|doesntExist|value|sum|max|min)\((?:[^()]|\([^()]*\))*\)$/s',$code)===1
            && !preg_match('/\b(?:fn|function|create|update|delete|insert|save|increment|decrement|upsert|restore|forceDelete|firstOrCreate|updateOrCreate|DB|Cache|Queue|Bus|Event)\b/',$code);
    }

    // The step with the values that only PHP has in the place of $this->user and of the constants of classes.
    private static function told(string $code, array $args): array
    {
        $given = array_values($args);
        $at = 0;
        $values = [];
        $code = preg_replace_callback('/\x01|(?:\$this|\x02)->(\w+)(?![\w(])|(?<![\w\\\\])((?:\\\\\w+)+)::([A-Za-z_]\w*)(?![\w(])/',static function (array $found) use ($given, &$at, &$values): string {
            if ($found[0]==="\1") $values[] = $given[$at++];
            elseif (($found[2] ?? '')!=='') {
                if ($found[3]==='class' || enum_exists($found[2]) || !defined("$found[2]::$found[3]") || !is_scalar($value = constant("$found[2]::$found[3]"))) return $found[0];
                $values[] = $value;
            } else {
                $test = context();
                $read = \Closure::bind(static fn(string $name) => isset($test->$name) ? [$test->$name] : null,null,$test::class);
                if (!$value = $read($found[1])) return $found[0];
                $values[] = $value[0];
            }
            return "\1";
        },$code);
        // An attribute is what the model of PHP shows, with its casts and accessors.
        $at = 0;
        $shown = [];
        $code = preg_replace_callback('/\x01((?:\??->\w+(?![\w(]))*)/',static function (array $found) use ($values, &$at, &$shown): string {
            $value = $values[$at++];
            if ($found[1]==='' || !$value instanceof Model) {
                $shown[] = $value;
                return $found[0];
            }
            foreach (preg_split('/\??->/',$found[1],-1,PREG_SPLIT_NO_EMPTY) as $name) $value = $value?->$name;
            $shown[] = $value;
            return "\1";
        },$code);
        return [$code,$shown];
    }

    /**
     * Why the rows that a step asks for are PHP's: a global scope of their model has conditions for its queries
     * now, such as the one of who is logged in, and Rust knows the scopes of the code of the model only.
     *
     * @param class-string|null $factory the model whose factory makes rows
     */
    private static function scoped(string $code, ?string $factory = null): ?string
    {
        $all = array_filter(array_map(static fn(array $own): array => array_diff(array_keys($own),[\Illuminate\Database\Eloquent\SoftDeletingScope::class]),Model::getAllGlobalScopes()));
        if (!$all) return null;
        $says = static function (iterable $classes) use ($all): ?string {
            foreach ($classes as $class) if (isset($all[$class]) && self::limits($class)) return class_basename($class).' has the global scope '.reset($all[$class]);
            return null;
        };
        // The relations of a query have theirs.
        if (preg_match('/->(?:or)?where\w*(?:Has|Have|Relation|Morph)\w*\(/i',$code) || $factory===null && preg_match('/->(?:has|doesntHave|orHas|with|load)(?!outGlobalScope|Trashed)\w*\(/',$code)) return $says(array_keys($all));
        preg_match_all('/(?<![\w\\\\])\\\\?((?:\w+\\\\)*\w+)::(\w+)\(/',$code,$found,PREG_SET_ORDER|PREG_OFFSET_CAPTURE);
        $asked = [];
        foreach ($found as $at=>$one) {
            if ($one[2][0]==='factory' || !isset($all[$one[1][0]])) continue;
            $chain = substr($code,$one[0][1],($found[$at+1][0][1] ?? strlen($code))-$one[0][1]);
            if (!str_contains($chain,'withoutGlobalScopes()')) $asked[] = $one[1][0];
        }
        // The factory asks for rows itself.
        static $asks = [];
        if ($factory!==null) $asks[$factory] ??= preg_match_all('/(\w+)::(?:query|where\w*|first\w*|find\w*|all|inRandomOrder|latest|pluck)\(/',(string)file_get_contents((string)(new \ReflectionClass($factory::factory()))->getFileName()),$names) ? $names[1] : [];
        if ($factory!==null && $asks[$factory]) array_push($asked,...array_filter(array_keys($all),static fn(string $class): bool => in_array(class_basename($class),$asks[$factory],true)));
        return $says($asked);
    }

    // Whether the global scopes of a model change its queries now.
    private static function limits(string $class): bool
    {
        try {
            $query = (new $class)->newQuery()->withoutGlobalScope(\Illuminate\Database\Eloquent\SoftDeletingScope::class)->toBase();
            return $query->toSql()!==(new $class)->newQueryWithoutScopes()->toBase()->toSql();
        } catch (\Throwable) {
            return true;
        }
    }

    private static function framework(): string
    {
        static $folder = null;
        return $folder ??= dirname((string)(new \ReflectionClass(Model::class))->getFileName(),4);
    }

    // The step with what the methods and the functions of the test give, and the facades: PHP calls them before
    // the factory, as it does for the arguments of any method. What a closure calls waits for the closure.
    private static function called(string $code, array $args, bool $strict): array
    {
        if (preg_match('/\b(?:fn|function|match)\b|\?|\x03/',$code)) return [$code,$args];
        $start = '/(?:(?:\$this|\x02)->\w+|(?<![\w\\\\>:])\\\\?(?:\w+\\\\)*\w+_[0-9a-f]{8}|(?<![\w\\\\])\\\\Illuminate\\\\Support\\\\Facades\\\\\w+::\w+)(?=\()/';
        for ($from = 0; preg_match($start,$code,$found,PREG_OFFSET_CAPTURE,$from);) {
            [$name,$at] = $found[0];
            $end = $at+strlen($name);
            for ($depth = 0, $quoted = null, $length = strlen($code); $end<$length; $end++) {
                $mark = $code[$end];
                if ($quoted!==null) { if ($mark==='\\') $end++; elseif ($mark===$quoted) $quoted = null; continue; }
                if ($mark==="'" || $mark==='"') $quoted = $mark;
                elseif ($mark==='(') $depth++;
                elseif ($mark===')' && --$depth===0) break;
            }
            $call = substr($code,$at,$end+1-$at);
            // The rows that it makes are a step of their own.
            $before = substr_count(substr($code,0,$at),"\1");
            $own = substr_count($call,"\1");
            $steps = expression($call,$strict);
            $value = (str_contains($call,"\2") ? inTest($steps) : $steps)(array_slice($args,$before,$own));
            array_splice($args,$before,$own,[$value]);
            $code = substr($code,0,$at)."\1".substr($code,$end+1);
            $from = $at+1;
        }
        return [$code,$args];
    }

    /** The states that a factory in Rust does not have, by the name of its model. */
    private static array $unknown = [];
    /** The steps whose values Rust does not know how to make. */
    private static array $valued = [];

    // The step with `->state([...])` in the place of the states that Rust does not have. PHP runs only them.
    private static function states(string $code, array $args, bool $strict): array
    {
        if (!self::$unknown || preg_match('/\b(?:fn|function|match)\b|\x03/',$code)) return [$code,$args];
        $tokens = self::tokens(self::variables($code));
        $out = [];
        $at = 0;
        for ($i = 0; $i<count($tokens); $i++) {
            $out[] = $tokens[$i];
            if ($tokens[$i]->text==='$_1') $at++;
            $class = ltrim($tokens[$i]->text,'\\');
            if (($tokens[$i+1] ?? null)?->text!=='::' || $tokens[$i+2]->text!=='factory' || ($tokens[$i+4] ?? null)?->text!==')' || !isset(self::$unknown[class_basename($class)])) continue;
            array_push($out,...array_slice($tokens,$i+1,4));
            $i += 4;
            $calls = self::calls($tokens,$i+1);
            // Each row of many may have other values.
            if (array_intersect(array_column($calls,0),['count','times','sequence','forEachSequence','createMany'])) continue;
            $known = self::$unknown[class_basename($class)];
            foreach ($calls as [$name,$own]) {
                $values = count(array_filter($own,static fn(\PhpToken $token): bool => $token->text==='$_1'));
                $text = self::marks(self::text($own));
                if (!isset($known[$name]) || str_contains($text,'::factory(') || !self::plain($class,$name)) {
                    // The factories inside of it have their states too.
                    [$inner,$given] = str_contains($text,'::factory(') ? self::states($text,array_slice($args,$at,$values),$strict) : [$text,null];
                    if ($given!==null && $inner!==$text) {
                        array_splice($args,$at,$values,$given);
                        $values = count($given);
                    }
                    $out[] = $inner;
                } else {
                    $steps = expression("\1".$text,$strict,true);
                    $plain = $class::factory();
                    $made = (str_contains($text,"\2") ? inTest($steps) : $steps)([$plain,...array_slice($args,$at,$values)]);
                    $gives = self::gives($plain,$made);
                    if ($gives===null) $out[] = $text;
                    else {
                        array_splice($args,$at,$values,[$gives]);
                        $values = 1;
                        $out[] = "->state(\1)";
                    }
                }
                $at += $values;
                $i += count($own);
            }
        }
        return [self::marks(self::text($out)),$args];
    }

    /**
     * The calls of the chain that goes on at this token: the name and the tokens of each.
     *
     * @param list<\PhpToken> $tokens
     * @return list<array{string, list<\PhpToken>}>
     */
    private static function calls(array $tokens, int $next): array
    {
        $calls = [];
        for (; ($tokens[$next] ?? null)?->text==='->' && ($tokens[$next+2] ?? null)?->text==='('; $next = $end+1) {
            for ($end = $next+2, $depth = 0; $token = $tokens[$end] ?? null; $end++) {
                if (in_array($token->text,['(','[','{'],true)) $depth++;
                elseif (in_array($token->text,[')',']','}'],true) && --$depth===0) break;
            }
            $calls[] = [$tokens[$next+1]->text,array_slice($tokens,$next,$end+1-$next)];
        }
        return $calls;
    }

    // The step with the arguments of its factory as PHP gives them, which it does before the factory makes a row.
    // Those with a factory or a closure stay: they wait for the row.
    private static function values(string $code, array $args, bool $strict): array
    {
        $tokens = self::tokens(self::variables($code));
        for ($start = 0; ($tokens[$start] ?? null) && $tokens[$start]->text!=='factory'; $start++);
        // Only the arguments of factory() itself are before the chain.
        if (($tokens[$start+2] ?? null)?->text!==')') return [$code,$args];
        $out = self::text(array_slice($tokens,0,$start+3));
        $at = $done = 0;
        foreach (self::calls($tokens,$start+3) as [$name,$own]) {
            $done += count($own);
            $count = count(array_filter($own,static fn(\PhpToken $token): bool => $token->text==='$_1'));
            $text = self::text(array_slice($own,3,-1));
            if (!preg_match('/^(?:\s*\$_1\s*,?)*$/',$text) && !preg_match('/::factory\(|\b(?:fn|function|match)\b|\x03|(?<![:?\w$])\w+:(?!:)/',$text)) {
                $steps = expression('['.self::marks($text).']',$strict,true);
                $given = (str_contains($text,'$_2') ? inTest($steps) : $steps)(array_slice($args,$at,$count));
                if (array_is_list($given)) {
                    array_splice($args,$at,$count,$given);
                    $count = count($given);
                    $own = [...array_slice($own,0,3),new \PhpToken(T_STRING,implode(',',array_fill(0,$count,'$_1'))),end($own)];
                } else {
                    // Named arguments: PHP goes on with what it has already.
                    array_walk_recursive($given,static function (mixed $one): void { if ($one instanceof \DateTimeInterface) throw new NeedsPhp('a named argument with a date'); });
                    array_splice($args,$at,$count,[$given]);
                    $count = 1;
                    $own = [...array_slice($own,0,3),new \PhpToken(T_STRING,'...$_1'),end($own)];
                }
            }
            $at += $count;
            $out .= self::text($own);
        }
        return [self::marks($out.self::text(array_slice($tokens,$start+3+$done))),$args];
    }

    /** What a state gives to the columns, or null when it does something else or reads the other columns. */
    private static function gives(\Illuminate\Database\Eloquent\Factories\Factory $plain, mixed $made): ?array
    {
        if (!is_object($made) || $made::class!==$plain::class) return null;
        $had = $new = [];
        foreach ((new \ReflectionObject($made))->getProperties() as $property) {
            if ($property->isStatic() || $property->getName()==='faker') continue;
            [$one,$two] = array_map(static fn(object $of): mixed => $property->isInitialized($of) ? $property->getValue($of) : null,[$plain,$made]);
            if ($one instanceof \Illuminate\Support\Collection && $two instanceof \Illuminate\Support\Collection) [$one,$two] = [$one->all(),$two->all()];
            if ($property->getName()==='states') [$had,$new] = [$one,$two];
            elseif ($one!==$two) return null;
        }
        if (count($new)<=count($had) || array_slice($new,0,count($had))!==$had) return null;
        $states = [];
        foreach (array_slice($new,count($had)) as $state) {
            if (!$state instanceof \Closure) return null;
            $function = new \ReflectionFunction($state);
            if ($function->getNumberOfParameters()>0) {
                if (!$function->getFileName()) return null;
                $lines = self::lines($function);
                foreach ($function->getParameters() as $parameter) if (preg_match_all('/\$'.$parameter->getName().'\b/',$lines)!==1) return null;
            }
            $states[] = @$state->bindTo($made) ?: $state;
        }
        // From here on the state has run: what it gave is the state, also when Rust refuses one of its values.
        $gives = [];
        foreach ($states as $state) $gives = [...$gives,...$state([],null)];
        foreach ($gives as &$value) if ($value instanceof Model) $value = $value->getKey();
        return $gives;
    }

    // Whether a method of a factory only says a state: PHP asks for it here, and again if the step stays in PHP.
    private static function plain(string $class, string $name): bool
    {
        static $known = [];
        return $known[$class][$name] ??= (static function () use ($class,$name): bool {
            $factory = $class::factory();
            if (!method_exists($factory,$name)) return false;
            $method = new \ReflectionMethod($factory,$name);
            if (!$method->getFileName()) return false;
            if (str_starts_with($method->getFileName(),self::framework())) return true;
            $body = self::lines($method);
            // An assignment, or a row of its own, before the state.
            if (!preg_match('/\)\s*(?::\s*[\w\\\\|?]+\s*)?\{\s*return\b/',$body)) return false;
            return !preg_match('/(?:->|::)(?:create|save|insert|update|delete|dispatch|forceCreate|firstOrCreate)\w*\(/',$body)
                || !preg_match('/->(?:after|has|for|count|times|sequence|recycle|connection|crossJoinSequence)\w*\(/',$body);
        })();
    }

    // The error that PHP alone would have of PostgreSQL, for a row whose events ran already.
    private static function denied(\Illuminate\Database\PostgresConnection $connection, string $step, array $answer): \Throwable
    {
        $text = 'SQLSTATE['.$answer['state'].']: '.substr($answer['php'],strlen('PostgreSQL: '));
        $error = new \PDOException($text);
        $error->errorInfo = [$answer['state'],7,'ERROR:  '.substr($answer['php'],strlen('PostgreSQL: '))];
        (new \ReflectionProperty(\PDOException::class,'code'))->setValue($error,$answer['state']);
        $class = $answer['state']==='23505' ? \Illuminate\Database\UniqueConstraintViolationException::class : \Illuminate\Database\QueryException::class;
        return new $class((string)$connection->getName(),str_replace("\1",'$value',$step),[],$error);
    }

    // Why the rows are PHP's: something listens now to a model that did not when Rust read the
    // application. Rust asks PHP for the events of the others only.
    private static function listened(): ?string
    {
        $events = app('events');
        foreach (array_keys(array_filter($events->getRawListeners())) as $event) {
            if (preg_match('/^eloquent\.(?:saving|creating|created|saved): (.+)$/',(string)$event,$found) && isset(self::$silent[ltrim($found[1],'\\')])) return 'the case listens to '.class_basename($found[1]);
        }
        return null;
    }

    /**
     * What listens to the queries and may miss something of those of Rust. The application hears of its inserts,
     * see executed(), without their values. A listener of a test may count all of them.
     */
    private static function counted(): ?string
    {
        static $known = [];
        static $own = null;
        $own ??= array_map(static fn(string $folder): string => realpath($folder).'/',[app_path(),base_path('vendor')]);
        foreach (app('events')->getRawListeners()[\Illuminate\Database\Events\QueryExecuted::class] ?? [] as $listener) {
            try {
                if (is_string($listener)) $listener = explode('@',$listener)+[1=>'handle'];
                $code = is_array($listener) ? new \ReflectionMethod(...array_slice($listener,0,2)) : ($listener instanceof \Closure ? new \ReflectionFunction($listener) : new \ReflectionMethod($listener,'__invoke'));
            } catch (\Throwable) {
                return 'what the case listens with';
            }
            [$file,$line] = [(string)$code->getFileName(),(int)$code->getStartLine()];
            // One that the test turned off, `if (! $recording) return;` with a variable that is false now.
            $guard = $known["guard $file:$line"] ??= is_file($file) && preg_match('/^[^{]*\{\s*if\s*\(\s*!\s*\$(\w+)\s*(?:\)|\|\|[^;{}]*\))\s*\{?\s*return;/s',self::lines($code),$found) ? $found[1] : '';
            if ($guard!=='' && ($code->getStaticVariables()[$guard] ?? null)===false) continue;
            if ($known["$file:$line"] ??= (static function () use ($own,$file,$code): bool {
                if (preg_match('~/Testing/|/vendor/(?:pestphp|phpunit)/~',$file)) return true;
                if (str_starts_with($file,$own[1]) || str_starts_with($file,self::framework())) return false;
                return !str_starts_with($file,$own[0]) || preg_match('/\bbindings\b|RawSql|->time\b/',self::lines($code))===1;
            })()) return basename($file).":$line";
        }
        return null;
    }

    // Tells the application of the rows that Rust wrote, such as a cache that forgets a table when it changes.
    private static function executed(\Illuminate\Database\PostgresConnection $connection, array $inserted): void
    {
        if (!$inserted || !app('events')->hasListeners(\Illuminate\Database\Events\QueryExecuted::class)) return;
        foreach ($inserted as [$table,$columns]) {
            $sql = 'insert into "'.str_replace('.','"."',$table).'" ("'.implode('", "',$columns).'") values ('.implode(', ',array_fill(0,count($columns),'?')).')';
            app('events')->dispatch(new \Illuminate\Database\Events\QueryExecuted($sql,array_fill(0,count($columns),null),0.0,$connection));
        }
    }

    // The object that the test gave to a column, of the text that Rust has.
    private static function original(string $column, mixed $value): mixed
    {
        foreach (self::$sent[$column] ?? [] as [$out,$given]) if ($out===$value) return $given;
        return $value;
    }

    // Eloquent leaves in the model what the test gave, and the database says it in its own way: 10 is 10.00 there.
    private static function asGiven(Model $model): void
    {
        if ($model::class!==self::$class) return;
        $attributes = $model->getAttributes();
        foreach (self::$sent as $column=>$values) {
            if (count($values)!==1 || !isset($attributes[$column]) || $model->hasCast($column) || in_array($column,$model->getDates(),true) || $model->hasSetMutator($column) || $model->hasAttributeSetMutator($column)) continue;
            [[$out,$given]] = $values;
            $kept = $attributes[$column];
            if ($kept===$given || !is_scalar($kept) || !is_scalar($out)) continue;
            if (is_numeric($kept) && is_numeric($out) ? (float)$kept===(float)$out : rtrim((string)$kept)===rtrim((string)$out)) $attributes[$column] = $given instanceof \BackedEnum ? $given->value : $given;
        }
        $model->setRawAttributes($attributes);
    }

    /** The models whose events began, the last one last, and those with their row, by class and key. */
    private static array $pending = [];
    private static array $made = [];
    private static ?\Throwable $thrown = null;

    private static bool $reading = false;

    /** The objects of the step that Rust gives back as they are. */
    private static array $held = [];

    // What the columns store for a value of a test.
    private static function set(string $class, array $columns): array
    {
        $model = new $class;
        // It is not a failure of the case: the whole step goes to PHP.
        foreach ($columns as $name=>$value) if (self::depends($model,(string)$name)) return ['error'=>"needs PHP (what $class stores in $name depends on its other columns)"];
        $had = $model->getAttributes();
        foreach ($columns as $name=>$value) $model->setAttribute($name,self::original((string)$name,$value));
        $changed = [];
        foreach ($model->getAttributes() as $name=>$value) {
            if (isset($columns[$name]) || !array_key_exists($name,$had) || $value!==$had[$name]) $changed[] = [$name,self::column($value)];
        }
        return ['columns'=>['array'=>$changed]];
    }

    // Whether the cast or the mutator of a column reads the other columns, which it does not have yet.
    private static function depends(Model $model, string $column): bool
    {
        static $known = [];
        return $known[$model::class][$column] ??= (static function () use ($model,$column): bool {
            $cast = explode(':',(string)($model->getCasts()[$column] ?? ''))[0];
            if ($cast!=='' && class_exists($cast) && method_exists($cast,'set')) {
                $set = new \ReflectionMethod($cast,'set');
                $body = self::lines($set);
                foreach ([0,3] as $place) {
                    $parameter = $set->getParameters()[$place] ?? null;
                    if ($parameter && preg_match_all('/\$'.$parameter->getName().'\b/',$body)>1) return true;
                }
            }
            $studly = \Illuminate\Support\Str::studly($column);
            foreach (["set{$studly}Attribute",\Illuminate\Support\Str::camel($column)] as $at=>$name) {
                if (!method_exists($model,$name) || $at===1 && !$model->hasAttributeMutator($column)) continue;
                $body = self::lines(new \ReflectionMethod($model,$name));
                if ($at===1 && preg_match('/set:\s*(?:static\s+)?(?:fn|function)\s*\([^()]*,[^()]*\$(\w+)\)/',$body,$second) && preg_match_all('/\$'.$second[1].'\b/',$body)>1) return true;
                if (preg_match('/\$this->(?!attributes\[[\'"]'.preg_quote($column,'/').'[\'"]\])\w+(?![\w(])/',$body)) return true;
            }
            return false;
        })();
    }

    // static::$password ??= Hash::make('password'), of a factory.
    private static function password(string $property, string $plain): array
    {
        $kept = new \ReflectionProperty(...explode('::',$property));
        $hash = $kept->isInitialized() ? $kept->getValue() : null;
        if ($hash===null) $kept->setValue(null,$hash = \Illuminate\Support\Facades\Hash::make($plain));
        return ['columns'=>['array'=>[['password',$hash]]]];
    }

    // What PDO sends for an attribute of a model: the text of an object that has one.
    private static function column(mixed $value): mixed
    {
        if ($value instanceof \Illuminate\Contracts\Database\Query\Expression) throw new NeedsPhp('an event gives an expression of SQL to a column');
        return self::out($value instanceof \Stringable && !$value instanceof Model && !$value instanceof \DateTimeInterface ? (string)$value : $value);
    }

    private static function columns(array $columns): array
    {
        $row = [];
        foreach ($columns as [$name,$value]) $row[$name] = self::in($value);
        return $row;
    }

    // What Model::save() does before its insert, with the row that the factory in Rust gives.
    private static function before(string $class, array $columns, bool $isReal): array
    {
        $model = new $class;
        $model->setRawAttributes($columns);
        // As Factory::store() names it, for Model::is().
        $model->setConnection($model->getConnection()->getName());
        if (!$isReal) {
            if ($model->usesUniqueIds()) $model->setUniqueIds();
            return self::changed($model,$columns);
        }
        $fire = (static fn(string $event) => $model->fireModelEvent($event))->bindTo(null,$class);
        if ($fire('saving')===false) throw new NeedsPhp("an event of $class stops the insert");
        if ($model->usesUniqueIds()) $model->setUniqueIds();
        if ($fire('creating')===false) throw new NeedsPhp("an event of $class stops the insert");
        self::$pending[] = $model;
        return self::changed($model,$columns);
    }

    // The afterMaking() that the factory gives to all of its rows, on the row that Rust is about to insert.
    private static function making(string $class, array $columns): array
    {
        $model = new $class;
        $model->setRawAttributes($columns);
        $factory = $class::factory();
        (static fn() => $factory->callAfterMaking(collect([$model])))->bindTo(null,\Illuminate\Database\Eloquent\Factories\Factory::class)();
        return self::changed($model,$columns);
    }

    private static function changed(Model $model, array $columns): array
    {
        $changed = [];
        foreach (array_diff_key($columns,$model->getAttributes()) as $name=>$_) throw new NeedsPhp("an event takes the column $name away");
        foreach ($model->getAttributes() as $name=>$value) {
            if (!array_key_exists($name,$columns) || $value!==$columns[$name]) $changed[] = [$name,self::column($value)];
        }
        return ['columns'=>['array'=>$changed]];
    }

    // And after it.
    private static function after(string $class, array $columns): array
    {
        $model = array_pop(self::$pending);
        if (!$model || $model::class!==$class) throw new \LogicException("The row of $class is not the one that its events began with");
        $model->setRawAttributes($columns);
        self::asGiven($model);
        $model->exists = $model->wasRecentlyCreated = true;
        (static function () use ($model): void {
            $model->fireModelEvent('created',false);
            $model->finishSave([]);
        })->bindTo(null,$class)();
        self::$made[$class][(string)$model->getKey()] = $model;
        return ['columns'=>['array'=>[]]];
    }

    // What Rust says of a step that it will not do the next time either: as rust_backend::is_refusal().
    private static function cannot(string $why): bool
    {
        return preg_match('/needs PHP|the application in Rust lacks the (?:class|method) /',$why)===1;
    }

    private static function refuse(string $code, ?string $why, bool $always, string $kind = 'rows'): null
    {
        if ($always) self::$php[$code] = $why;
        self::note('php',$code,(string)$why,$kind);
        return null;
    }

    // LARAVEL_TESTING_RS_DATA_LOG: who made the rows of each step, for `suite test --data-report`.
    public static function note(string $who, string $code, string $why, string $kind = 'rows'): void
    {
        static $log = null;
        $log ??= getenv('LARAVEL_TESTING_RS_DATA_LOG') ?: '';
        if ($log!=='') file_put_contents($log,json_encode([$who,str_replace("\1",'$value',$code),$why,$kind],JSON_UNESCAPED_SLASHES|JSON_INVALID_UTF8_SUBSTITUTE)."\n",FILE_APPEND|LOCK_EX);
    }

    /** @param Model|class-string|null $class the model of the step, or null for a table */
    private static function connection(Model|string|null $class, ?string &$why): ?\Illuminate\Database\Connection
    {
        if ($class!==null && !is_subclass_of($class,Model::class)) return null;
        $database = app('db');
        if (!$database instanceof \Illuminate\Database\DatabaseManager || $database instanceof \Mockery\MockInterface) { $why = 'the case has its own database'; return null; }
        $connection = $class===null ? $database->connection() : (is_object($class) ? $class : new $class)->getConnection();
        $sqlite = getenv('LARAVEL_TESTING_RS_DATA_DRIVER')==='sqlite';
        if ($sqlite ? !$connection instanceof \Illuminate\Database\SQLiteConnection : !$connection instanceof \Illuminate\Database\PostgresConnection) {
            $why = $sqlite ? 'needs PHP (the case connection is not SQLite)' : 'it is not PostgreSQL';
            return null;
        }
        if ($connection!==$database->connection()) { $why = 'its model has another connection'; return null; }
        // PHP counts the queries that it hears.
        if (Registry::$queryCounts) { $why = 'the case counts its queries'; return null; }
        // Without a transaction of the case, PHP may ask for a new connection at any time.
        if ($connection->transactionLevel()<1) {
            $why = $sqlite ? 'needs PHP (the SQLite case has no transaction)' : 'the case has no transaction';
            return null;
        }
        if ($connection->logging()) { $why = 'the case reads the query log'; return null; }
        if ($listener = self::counted()) { $why = "$listener listens to the queries"; return null; }
        return $connection;
    }

    // Gives the process in Rust the socket of this connection: both keep it open, and use it by turns.
    private static function lend(\Illuminate\Database\PostgresConnection $connection, string $path): bool
    {
        self::close();
        // With encryption the bytes of the socket are PHP's alone.
        $own = $connection->selectOne('select inet_client_port() as port, coalesce((select ssl from pg_stat_ssl where pid = pg_backend_pid()), false) as ssl, coalesce((select encrypted from pg_stat_gssapi where pid = pg_backend_pid()), false) as gss');
        $sockets = [];
        foreach (scandir('/dev/fd') ?: [] as $number) {
            if ((int)$number<3 || !($file = @fopen("php://fd/$number",'r+'))) continue;
            if (((fstat($file)['mode'] ?? 0)&0170000)===0140000) $sockets[] = $file;
        }
        $why = match (true) {
            !$own->port=>'the connection to PostgreSQL is no TCP connection',
            $own->ssl || $own->gss=>'the connection to PostgreSQL is encrypted: sslmode=disable and gssencmode=disable in the tests',
            !$sockets || count($sockets)>250=>'PHP does not find the socket of its connection',
            default=>null,
        };
        try {
            $socket = $why===null ? socket_create(AF_UNIX,SOCK_STREAM,0) : null;
            if ($socket && !@socket_connect($socket,$path)) $why = 'the process of the data in Rust does not answer';
            if ($why===null) {
                self::$socket = $socket;
                self::send(['port'=>(int)$own->port,'to'=>(int)$connection->getConfig('port'),'key'=>(string)config('app.key')]);
                socket_sendmsg($socket,['iov'=>['s'],'control'=>[['level'=>SOL_SOCKET,'type'=>SCM_RIGHTS,'data'=>$sockets]]]);
                $ready = self::receive();
                $why = $ready['php'] ?? null;
                self::$silent = array_fill_keys($ready['silent'] ?? [],true);
            }
        } catch (\RuntimeException $e) {
            $why = $e->getMessage();
        }
        if ($why!==null) {
            self::close();
            self::$off = true;
            self::note('php','every step of a PHP process',$why);
            return false;
        }
        self::$lent = $connection->getPdo();
        return true;
    }

    // The case cannot go on: the rows that Rust had begun are in its transaction. The next ones are PHP's.
    private static function ended(): never
    {
        self::close();
        self::$off = true;
        throw new \RuntimeException('The process of the data in Rust ended');
    }

    private static function close(): void
    {
        if (self::$socket) socket_close(self::$socket);
        self::$socket = self::$lent = null;
    }

    private static function ask(array $request, ?int $limit = null): array
    {
        self::send($request,$limit);
        return self::receive();
    }

    private static function send(array $message, ?int $limit = null): void
    {
        $json = json_encode($message,JSON_UNESCAPED_SLASHES|JSON_UNESCAPED_UNICODE|JSON_PRESERVE_ZERO_FRACTION);
        if ($json===false) throw new NeedsPhp('a value that is not text');
        if ($limit!==null && strlen($json)>$limit) throw new NeedsPhp('the SQLite data request is too large');
        $bytes = pack('N',strlen($json)).$json;
        for ($sent = 0; $sent<strlen($bytes); $sent += $count) {
            $count = @socket_write(self::$socket,substr($bytes,$sent));
            if ($count===false || $count===0) self::ended();
        }
    }

    private static function receive(): array
    {
        $read = static function (int $length): string {
            for ($bytes = ''; strlen($bytes)<$length; $bytes .= $part) {
                $part = @socket_read(self::$socket,$length-strlen($bytes));
                // The rows that it had begun are in the transaction of the case: the case fails.
                if ($part===false || $part==='') self::ended();
            }
            return $bytes;
        };
        return json_decode($read(unpack('N',$read(4))[1]),true,512,JSON_THROW_ON_ERROR);
    }

    // $column: the one that the value is for. $isNested: it is inside of the array that a column stores.
    private static function out(mixed $value, ?string $column = null, bool $isNested = false): mixed
    {
        $out = self::sent($value,$column,$isNested);
        if ($column!==null && !$isNested && !$value instanceof Model && !$value instanceof \Closure) {
            if (is_array($value)) {
                $hasObjects = $hasModels = false;
                array_walk_recursive($value,static function (mixed $one) use (&$hasObjects, &$hasModels): void {
                    $hasObjects = $hasObjects || is_object($one);
                    $hasModels = $hasModels || $one instanceof Model;
                });
                if ($hasObjects && !$hasModels) self::$sent[$column][] = [self::in($out),$value];
            } elseif (is_scalar($out)) self::$sent[$column][] = [$out,$value];
        }
        return $out;
    }

    private static function sent(mixed $value, ?string $column, bool $isNested): mixed
    {
        if ($value instanceof \BackedEnum) return $value->value;
        if ($value instanceof Model) {
            if (!$value->exists) throw new NeedsPhp('a model without its row');
            $row = $value->getAttributes();
            return ['model'=>[$value::class,['array'=>array_map(static fn($name,$one)=>[$name,self::sent($one,null,false)],array_keys($row),$row)]]];
        }
        // The JSON of a column has a date as Carbon says it.
        if ($isNested && $value instanceof \DateTimeInterface && $value instanceof \JsonSerializable) return $value->jsonSerialize();
        if ($value instanceof \DateTimeInterface) return $value->format('Y-m-d H:i:s');
        if (is_array($value)) {
            $items = [];
            foreach ($value as $key=>$item) $items[] = [$key,self::out($item,$column ?? (is_string($key) ? $key : null),$column!==null)];
            return ['array'=>$items];
        }
        if (is_scalar($value) || $value===null) return $value;
        // whereIn('id',$ids) takes a collection as its array.
        if ($value instanceof \Illuminate\Support\Collection && !$value instanceof \Illuminate\Database\Eloquent\Collection && self::$reading) return self::out($value->all());
        self::$held[] = $value;
        return ['held'=>count(self::$held)-1];
    }

    private static function in(mixed $value): mixed
    {
        if (!is_array($value)) return $value;
        if (isset($value['held'])) return self::$held[$value['held']];
        if (isset($value['model'])) {
            [$class,$columns] = $value['model'];
            $model = new $class;
            // The one that its events had.
            if ($heard = self::$made[$class][(string)array_column($columns,1,0)[$model->getKeyName()]] ?? null) return $heard;
            // As Eloquent leaves the model that it has just inserted.
            $model->setRawAttributes(array_column($columns,1,0));
            self::asGiven($model);
            $model->syncOriginal();
            $model->setConnection($model->getConnection()->getName());
            $model->exists = $model->wasRecentlyCreated = true;
            return $model;
        }
        $items = [];
        foreach ($value['array'] as [$key,$item]) $items[self::in($key)] = self::in($item);
        $first = reset($items);
        return $first instanceof Model ? $first->newCollection($items) : $items;
    }
}
