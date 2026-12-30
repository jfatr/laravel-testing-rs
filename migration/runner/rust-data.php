<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Database\Eloquent\Model;

// The rows of `Issue::factory()->...->create()`, made by the process of `[data]` (unit/data.rs) on this
// process's own connection to PostgreSQL. What Rust can't make, or a case where it would not be the same,
// stays with PHP: create() answers null.
final class RustData
{
    /** @var resource|\Socket|null */
    private static $socket = null;
    private static ?\PDO $lent = null;
    private static bool $off = false;
    /** Steps that Rust refused: their code => the reason. */
    private static array $php = [];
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
        if (preg_match('/::(?:creating|created|saving|saved|observe|withoutEvents|flushEventListeners|unsetEventDispatcher|listen)\(|\bEvent::|DB::(?:enableQueryLog|listen)|expectsDatabaseQueryCount/',$code)) {
            self::$changed = app();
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
        [$code,$args] = self::called($code,array_values($args),$strict);
        try {
            [$told,$given] = self::told($code,$args);
            $answer = self::exchange($connection,$path,20,[$told,$given]);
            if ($answer===null) return null;
        } catch (\UnexpectedValueException $value) {
            return self::refuse($step,$value->getMessage(),false);
        }
        if (isset($answer['php'])) return self::refuse($step,$answer['php'],str_contains($answer['php'],'needs PHP'));
        self::note('rust',$step,'');
        return [self::in($answer['value'])];
    }

    /** Asks Rust for a step, and runs in PHP the events that it says meanwhile. */
    private static function exchange(\Illuminate\Database\PostgresConnection $connection, string $path, int $step, array $args): ?array
    {
        self::$held = [];
        $values = array_map(self::out(...),array_values($args));
        if (self::$lent!==$connection->getPdo() && !self::lend($connection,$path)) return null;
        $now = \Carbon\Carbon::hasTestNow() ? now()->utc()->format('Y-m-d\TH:i:s.u\Z') : null;
        [self::$pending,self::$made,self::$thrown] = [[],[],null];
        for ($answer = self::ask(['step'=>$step,'args'=>$values,'now'=>$now]); isset($answer['event']); $answer = self::ask($told)) {
            try {
                $columns = self::columns($answer['columns']);
                $told = match ($answer['event']) {
                    'before'=>self::before($answer['class'],$columns),
                    'after'=>self::after($answer['class'],$columns),
                    'set'=>self::set($answer['class'],$columns),
                };
            } catch (\Throwable $e) {
                self::$thrown = $e;
                $told = ['error'=>$e->getMessage()];
            }
        }
        // What an event throws is what create() throws.
        if (self::$thrown) throw self::$thrown;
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
        $model = is_string($args[0]) ? null : $args[0]::class;
        if ($step===20) {
            if (!preg_match('/^\\\\?([\w\\\\]+)::/',$args[0],$class) || !is_subclass_of($class[1],Model::class)) return null;
            $model = $class[1];
            // value() reads the column through the model: a cast or an accessor of PHP gives what it gives.
            if (preg_match('/->value\(\s*(?:(\x01)|[\'"](\w+)[\'"])\s*\)$/',$args[0],$column)) {
                $key = ($column[1] ?? '')!=='' ? end($args) : $column[2];
                $row = new $model;
                if (is_string($key) && ($row->hasCast($key) || $row->hasGetMutator($key) || $row->hasAttributeGetMutator($key))) return self::refuse($name,'value() of a column with a cast',false,'reads');
            }
        }
        $connection = self::connection($model,$why);
        if (!$connection) return self::refuse($name,$why,false,'reads');
        try {
            if ($step===20) {
                [$code,$given] = self::told($args[0],array_slice($args,2));
                $args = [$code,$given];
            } else foreach ($args as &$one) if (is_array($one)) foreach ($one as $column=>$value) $one[$column] = self::column($value);
            unset($one);
            $answer = self::exchange($connection,$path,$step,$args);
        } catch (\UnexpectedValueException $value) {
            return self::refuse($name,$value->getMessage(),false,'reads');
        }
        if ($answer===null) return null;
        if (isset($answer['php'])) return self::refuse($name,$answer['php'],$step===20 && str_contains($answer['php'],'needs PHP'),'reads');
        self::note('rust',$name,'','reads');
        return [self::in($answer['value'])];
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
        return [$code,$values];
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

    /** The models whose events began, the last one last, and those with their row, by class and key. */
    private static array $pending = [];
    private static array $made = [];
    private static ?\Throwable $thrown = null;

    /** The objects of the step that Rust gives back as they are. */
    private static array $held = [];

    // What the columns store for a value of a test.
    private static function set(string $class, array $columns): array
    {
        $model = new $class;
        $had = $model->getAttributes();
        foreach ($columns as $name=>$value) $model->setAttribute($name,$value);
        $changed = [];
        foreach ($model->getAttributes() as $name=>$value) {
            if (isset($columns[$name]) || !array_key_exists($name,$had) || $value!==$had[$name]) $changed[] = [$name,self::column($value)];
        }
        return ['columns'=>['array'=>$changed]];
    }

    // What PDO sends for an attribute of a model: the text of an object that has one.
    private static function column(mixed $value): mixed
    {
        if ($value instanceof \Illuminate\Contracts\Database\Query\Expression) throw new \UnexpectedValueException('an event gives an expression of SQL to a column');
        return self::out($value instanceof \Stringable && !$value instanceof Model && !$value instanceof \DateTimeInterface ? (string)$value : $value);
    }

    private static function columns(array $columns): array
    {
        $row = [];
        foreach ($columns as [$name,$value]) $row[$name] = self::in($value);
        return $row;
    }

    // What Model::save() does before its insert, with the row that the factory in Rust gives.
    private static function before(string $class, array $columns): array
    {
        $model = new $class;
        $model->setRawAttributes($columns);
        // As Factory::store() names it, for Model::is().
        $model->setConnection($model->getConnection()->getName());
        $fire = (static fn(string $event) => $model->fireModelEvent($event))->bindTo(null,$class);
        if ($fire('saving')===false) throw new \LogicException("An event of $class stopped the insert, which rust_data does not follow");
        if ($model->usesUniqueIds()) $model->setUniqueIds();
        if ($fire('creating')===false) throw new \LogicException("An event of $class stopped the insert, which rust_data does not follow");
        self::$pending[] = $model;
        $changed = [];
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
        $model->exists = $model->wasRecentlyCreated = true;
        (static function () use ($model): void {
            $model->fireModelEvent('created',false);
            $model->finishSave([]);
        })->bindTo(null,$class)();
        self::$made[$class][(string)$model->getKey()] = $model;
        return ['columns'=>['array'=>[]]];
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

    /** @param class-string|null $class the model of the step, or null for a table */
    private static function connection(?string $class, ?string &$why): ?\Illuminate\Database\PostgresConnection
    {
        if ($class!==null && !is_subclass_of($class,Model::class)) return null;
        $database = app('db');
        if (!$database instanceof \Illuminate\Database\DatabaseManager || $database instanceof \Mockery\MockInterface) { $why = 'the case has its own database'; return null; }
        $connection = $class===null ? $database->connection() : (new $class)->getConnection();
        if (!$connection instanceof \Illuminate\Database\PostgresConnection) { $why = 'it is not PostgreSQL'; return null; }
        if ($connection!==$database->connection()) { $why = 'its model has another connection'; return null; }
        // PHP counts the queries that it hears.
        if (Registry::$queryCounts) { $why = 'the case counts its queries'; return null; }
        // Without a transaction of the case, PHP may ask for a new connection at any time.
        if ($connection->transactionLevel()<1) { $why = 'the case has no transaction'; return null; }
        if ($connection->logging()) { $why = 'the case reads the query log'; return null; }
        return $connection;
    }

    // Gives the process in Rust the socket of this connection: both keep it open, and use it by turns.
    private static function lend(\Illuminate\Database\PostgresConnection $connection, string $path): bool
    {
        self::close();
        $port = $connection->selectOne('select inet_client_port() as port, current_setting(\'ssl\') as ssl')->port ?? null;
        $sockets = [];
        foreach (scandir('/dev/fd') ?: [] as $number) {
            if ((int)$number<3 || !($file = @fopen("php://fd/$number",'r+'))) continue;
            if (((fstat($file)['mode'] ?? 0)&0170000)===0140000) $sockets[] = $file;
        }
        $socket = socket_create(AF_UNIX,SOCK_STREAM,0);
        if (!$port || !$sockets || count($sockets)>250 || !@socket_connect($socket,$path)) {
            self::$off = true;
            return false;
        }
        self::$socket = $socket;
        self::send(['port'=>(int)$port,'key'=>(string)config('app.key')]);
        socket_sendmsg($socket,['iov'=>['s'],'control'=>[['level'=>SOL_SOCKET,'type'=>SCM_RIGHTS,'data'=>$sockets]]]);
        if ((self::receive()['ready'] ?? null)!==true) {
            self::$off = true;
            return false;
        }
        self::$lent = $connection->getPdo();
        return true;
    }

    private static function close(): void
    {
        if (self::$socket) socket_close(self::$socket);
        self::$socket = self::$lent = null;
    }

    private static function ask(array $request): array
    {
        self::send($request);
        return self::receive();
    }

    private static function send(array $message): void
    {
        $json = json_encode($message,JSON_UNESCAPED_SLASHES|JSON_UNESCAPED_UNICODE|JSON_PRESERVE_ZERO_FRACTION);
        if ($json===false) throw new \UnexpectedValueException('a value that is not text');
        $bytes = pack('N',strlen($json)).$json;
        for ($sent = 0; $sent<strlen($bytes); $sent += $count) {
            $count = socket_write(self::$socket,substr($bytes,$sent));
            if ($count===false) throw new \RuntimeException('The process of the data in Rust ended');
        }
    }

    private static function receive(): array
    {
        $read = static function (int $length): string {
            for ($bytes = ''; strlen($bytes)<$length; $bytes .= $part) {
                $part = socket_read(self::$socket,$length-strlen($bytes));
                // The rows that it had begun are in the transaction of the case: the case fails.
                if ($part===false || $part==='') throw new \RuntimeException('The process of the data in Rust ended');
            }
            return $bytes;
        };
        return json_decode($read(unpack('N',$read(4))[1]),true,512,JSON_THROW_ON_ERROR);
    }

    private static function out(mixed $value): mixed
    {
        if ($value instanceof \BackedEnum) return $value->value;
        if ($value instanceof Model) {
            if (!$value->exists) throw new \UnexpectedValueException('a model without its row');
            return ['model'=>[$value::class,self::out($value->getAttributes())]];
        }
        if ($value instanceof \DateTimeInterface) return $value->format('Y-m-d H:i:s');
        if (is_array($value)) {
            $items = [];
            foreach ($value as $key=>$item) $items[] = [$key,self::out($item)];
            return ['array'=>$items];
        }
        if (is_scalar($value) || $value===null) return $value;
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
            $model->setRawAttributes(array_column($columns,1,0),true);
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
