<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name};

// What a test file uses by a name that no import of it has: the support files that it loads itself,
// the aliases of the facades, and the functions and constants of PHP and of the packages.
trait UnitLoadedNames
{
    // PHP loads this test file itself: its functions and its classes are there, and what it runs at its start ran.
    public bool $ownFile = false;
    public array $knownRows = []; // test => its rows, [name, arguments]
    private array $loadedFiles = []; // relative path => digest, of this test file, in the order that PHP loads them
    private array $loadedClasses = []; // small name => [class, digest]
    private array $supportFiles = []; // path => [digest, functions, classes, constants, the files it loads]
    private array $facadeAliases = []; // application root => [alias => class]
    private array $packageFunctions = []; // application root => [name => digest]
    private array $fileImports = [];

    // require_once __DIR__.'/../Helpers/Orders.php', of a file of the application or its tests.
    // The runner loads it before the test case (runner/suite.php), as PHP does.
    private function loadsFile(E $x): bool
    {
        if (!$this->testingApi || $this->applicationRoot===null || !$x instanceof E\Include_ ||
            !in_array($x->type,[E\Include_::TYPE_REQUIRE_ONCE,E\Include_::TYPE_REQUIRE,E\Include_::TYPE_INCLUDE_ONCE],true)) return false;
        $path = self::literalPath($x->expr);
        $path = $path===null ? false : realpath($path);
        $root = realpath($this->applicationRoot).'/';
        if (!$path || !str_starts_with($path,$root) || str_starts_with($path,$root.'vendor/')) return false;
        $this->loadSupport($path,$root);
        return true;
    }

    private array $caseParents = [];

    private function pestRows(E\FuncCall $case, ?array $exception): ?array
    {
        [$title] = argsOf($case,2);
        $test = $this->caseLabel($case,$this->caseParents,null);
        if (!$rows=$this->knownRows[$test] ?? null) return null;
        $found = [];
        foreach ($rows as $row) {
            [$label] = $row;
            $node = clone $case;
            $node->setAttribute('pestRow',[$test,$label,count($rows),$row[2] ?? null]);
            $found[] = [$node,$case->getAttribute('phpunit') ? 'dataset '.($label[0]==='#' ? '"'.$label.'"' : $label) : $label,[],$exception];
        }
        return $found;
    }

    // $folder: what __DIR__ is, where the file of the path is known.
    public static function literalPath(E $x, ?string $folder = null): ?string
    {
        if ($x instanceof S\String_) return $x->value;
        if ($x instanceof S\MagicConst\Dir) return $folder;
        if (!$x instanceof E\BinaryOp\Concat) return null;
        $left = self::literalPath($x->left,$folder);
        $right = self::literalPath($x->right,$folder);
        return $left===null || $right===null ? null : $left.$right;
    }

    private function loadSupport(string $path, string $root): void
    {
        $name = substr($path,strlen($root));
        if (isset($this->loadedFiles[$name])) return;
        if (!isset($this->supportFiles[$path])) {
            $source = $this->readSource($path,$path);
            $functions = $classes = $constants = $loads = $imports = [];
            $namespace = '';
            $strict = false;
            $tree = $this->sourceTree($source,$path);
            if (($tree[0] ?? null) instanceof T\Namespace_ && count($tree)===1) {
                $namespace = $tree[0]->name ? $tree[0]->name.'\\' : '';
                $tree = $tree[0]->stmts;
            }
            foreach ($tree as $stmt) {
                $stmt = $this->unwrapGuardedHelper($stmt);
                if ($stmt instanceof T\Declare_ && (string)$stmt->declares[0]->key==='strict_types') $strict = $stmt->declares[0]->value->value===1;
                elseif ($stmt instanceof T\Use_ || $stmt instanceof T\GroupUse) {
                    foreach ($stmt->uses as $use) if (($use->type ?: $stmt->type)===T\Use_::TYPE_NORMAL)
                        $imports[strtolower((string)$use->getAlias())] = ($stmt instanceof T\GroupUse ? $stmt->prefix.'\\' : '').$use->name;
                } elseif ($stmt instanceof T\Function_ && $namespace==='') $functions[(string)$stmt->name] = $stmt;
                elseif ($stmt instanceof T\ClassLike && $stmt->name) $classes[] = $namespace.$stmt->name;
                elseif ($stmt instanceof T\Const_ && $namespace==='') foreach ($stmt->consts as $constant) $constants[(string)$constant->name] = $constant->value;
                elseif ($stmt instanceof T\Expression && $stmt->expr instanceof E\Include_ && ($next=self::literalPath($stmt->expr->expr))!==null &&
                    ($next=realpath($next)) && str_starts_with($next,$root)) $loads[] = $next;
            }
            $this->supportFiles[$path] = [hash('sha256',$source),array_map(static fn($function)=>[$function,$imports,$strict],$functions),$classes,$constants,$loads];
        }
        [$hash,$functions,$classes,$constants,$loads] = $this->supportFiles[$path];
        $this->loadedFiles[$name] = $hash;
        $this->sourceHashes[$name] = $hash;
        foreach ($loads as $next) if (!str_starts_with($next,$root.'vendor/')) $this->loadSupport($next,$root);
        $this->helpers += $functions;
        foreach ($classes as $class) $this->loadedClasses[strtolower($class)] = [$class,$hash];
        foreach ($constants as $constant=>$value) if ($this->constantValue($value)) $this->constants[$constant] ??= $value;
    }

    // Hash::make() without an import: Laravel gives its facades, and those of the packages, a short name.
    private function facadeAlias(string $name): string
    {
        if (!$this->testingApi || $this->applicationRoot===null || str_contains($name,'\\')) return $name;
        $aliases = $this->facadeAliases[$this->applicationRoot] ??= (function (string $root): array {
            $found = [];
            $facade = "$root/vendor/laravel/framework/src/Illuminate/Support/Facades/Facade.php";
            // defaultAliases(): 'Hash' => Hash::class, in the namespace of the facades unless it says another.
            if (is_file($facade) && preg_match_all("/^\s*'(\w+)' => (\w+)::class,$/m",(string)file_get_contents($facade),$rows,PREG_SET_ORDER))
                foreach ($rows as [,$alias,$class]) $found[$alias] = "Illuminate\\Support\\Facades\\$class";
            foreach (['Arr','Str','Number','Js','Uri','Benchmark'] as $class) if (isset($found[$class])) $found[$class] = "Illuminate\\Support\\$class";
            if (isset($found['Eloquent'])) $found['Eloquent'] = 'Illuminate\\Database\\Eloquent\\Model';
            $installed = json_decode((string)@file_get_contents("$root/vendor/composer/installed.json"),true) ?: [];
            foreach ($installed['packages'] ?? [] as $package) foreach ($package['extra']['laravel']['aliases'] ?? [] as $alias=>$class) $found[$alias] ??= ltrim($class,'\\');
            return $found;
        })($this->applicationRoot);
        return $aliases[$name] ?? $name;
    }

    // Functions of PHP that only compute their answer from their arguments, besides those of PestCompiler::FUNCTIONS.
    private const PURE_FUNCTIONS = '/^(?:ctype_\w+|mb_(?!internal_encoding|regex|substitute_character|language|http_|detect_order|send_mail|parse_str|ereg|decode_numericentity)\w+|bc(?!scale)\w+|'.
        'str_\w+|str(?:n|r|i|c|s|p|t|l)\w*|substr\w*|array_(?!walk|map|multisort|push|pop|shift|unshift|splice)\w+|is_(?!uploaded_file)\w+|'.
        'json_\w+|hash_(?!file|hmac_file|update|init|final|copy|pbkdf2)\w+|password_(?:hash|verify|get_info|needs_rehash)|'.
        'inet_(?:pton|ntop)|ip2long|long2ip|addc?slashes|stripc?slashes|quotemeta|similar_text|soundex|metaphone|levenshtein|nl2br|'.
        '(?:dec|bin|hex|oct)(?:oct|bin|hex|dec)|base_convert|vsprintf|sprintf|number_format|fdiv|hypot|pi|exp|log|log2|log1p|expm1|a?(?:sin|cos|tan)h?|atan2|deg2rad|rad2deg|'.
        'htmlentities|htmlspecialchars_decode|ucwords|ucfirst|lcfirst|crc32|sha1|md5|convert_uu\w+|quoted_printable_\w+|'.
        'date_(?:create|create_immutable|diff|interval_format|parse|parse_from_format|format|timestamp_get)|checkdate|gmdate|idate|mktime|gmmktime|cal_\w+|'.
        'preg_(?:quote|grep|split)|array|key_exists|sizeof|join|chop|nl_langinfo|money|iconv\w*|gz(?:deflate|inflate|encode|decode)|zlib_(?:encode|decode)|intl_\w+|grapheme_\w+|normalizer_\w+|idn_to_\w+|'.
        'get_mangled_object_vars|spl_object_(?:id|hash)|get_resource_type|enum_exists|array_walk_recursive|random_int|lcg_value|range|php_sapi_name|php_uname|phpversion|extension_loaded|sys_getloadavg)$/D';

    // A function of PHP or of a package that a test may call as those of the fixed list. Never one that takes a variable by
    // reference: what it writes would be lost.
    private function callableFunction(E\FuncCall $x): bool
    {
        if (!$this->testingApi || !$x->name instanceof Name || !$x->name->isUnqualified() && !$x->name->isFullyQualified()) return false;
        $name = strtolower($x->name->toString());
        if (isset($this->helpers[$x->name->toString()])) return false;
        if (function_exists($name) && ($function=new ReflectionFunction($name))->isInternal()) {
            return preg_match(self::PURE_FUNCTIONS,$name) && !$function->isDeprecated() &&
                !array_any($function->getParameters(),static fn($param)=>$param->isPassedByReference());
        }
        if ($this->applicationRoot===null) return false;
        $functions = $this->packageFunctions[$this->applicationRoot] ??= $this->indexPackageFunctions($this->applicationRoot);
        if (!isset($functions[$name])) return false;
        $this->sourceHashes[$name.'()'] = $functions[$name];
        return true;
    }

    // The global functions of the packages, such as csrf_token(), that do not touch files or processes themselves.
    private function indexPackageFunctions(string $root): array
    {
        global $parser;
        $installed = json_decode((string)@file_get_contents("$root/vendor/composer/installed.json"),true) ?: [];
        $found = [];
        foreach ($installed['packages'] ?? [] as $package) {
            if (($package['name'] ?? '')!=='laravel/framework') continue;
            foreach ($package['autoload']['files'] ?? [] as $file) {
                $path = "$root/vendor/composer/".($package['install-path'] ?? '')."/$file";
                if (!is_file($path) || filesize($path)>400_000) continue;
                $source = (string)file_get_contents($path);
                if (!str_contains($source,'function ')) continue;
                try {
                    $tree = $parser->parse($source) ?? [];
                } catch (PhpParser\Error) {
                    continue;
                }
                $hash = null;
                foreach ($tree as $stmt) {
                    $stmt = $this->unwrapGuardedHelper($stmt);
                    if (!$stmt instanceof T\Function_ || $stmt->byRef || array_any($stmt->params,static fn($param)=>$param->byRef)) continue;
                    if (preg_match('/^(?:dd|dump|ddd|ray|fake|test|it|expect|exit_\w+)$/i',(string)$stmt->name) || $this->directEffect($stmt)) continue;
                    if ($hash===null) $this->readSource($path,$path);
                    $found[strtolower((string)$stmt->name)] = $hash ??= hash('sha256',$source);
                }
            }
        }
        return $found;
    }

    // A constant that PHP itself defines, not the application.
    private function builtInConstant(string $name): bool
    {
        static $known = null;
        if ($known===null) {
            $all = get_defined_constants(true);
            unset($all['user']);
            $known = array_merge(...array_values($all));
        }
        return $this->testingApi && isset($known[$name]) && is_scalar($known[$name]) && !isset($this->constants[$name]);
    }
}
