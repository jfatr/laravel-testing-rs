<?php

/*
 * Runs random PHP expressions in PHP and in the evaluator that `suite rust` has in Rust (migration/unit/), and
 * prints each one that the evaluator answers wrong. "Needs PHP" is no wrong answer.
 *
 *     php migration/record.php [SEED] [COUNT] [ANSWERS]
 *
 * The same seed and count give the same expressions. ANSWERS is a new file for what the evaluator said of each one.
 * It needs PHP 8.4, cargo and `composer install --working-dir=php`.
 */

namespace Recorder;

use Illuminate\Support\Carbon;

require __DIR__.'/../php/vendor/autoload.php';
error_reporting(E_ALL & ~E_DEPRECATED);
ini_set('precision', '14');
ini_set('serialize_precision', '-1');
date_default_timezone_set('UTC');

// Before the time that recording takes, and where the user is.
if ($given = $argv[3] ?? null) {
    if ($given[0] !== '/') {
        $given = getcwd()."/$given";
    }
    if (!@fopen($given, 'x')) {
        fwrite(STDERR, "ANSWERS is a new file, and $given is there or can't be made\n");
        exit(2);
    }
    $isWhole = false;
    register_shutdown_function(static function () use ($given, &$isWhole): void { $isWhole || unlink($given); });
}

$seed = (int) ($argv[1] ?? random_int(1, 999_999_999));
$count = (int) ($argv[2] ?? 50_000);
mt_srand($seed);

// The lists at the end of this file. A line is an expression, and `{s}` in it, one of the list `s`.
$grammar = ['any' => []];
foreach (explode("\n## ", file_get_contents(__FILE__, offset: __COMPILER_HALT_OFFSET__)) as $list) {
    $lines = explode("\n", trim($list));
    $name = strtok(array_shift($lines), ' ');
    $grammar[$name] = $lines;
    // What is only written says nothing alone.
    if (!str_ends_with($name, '=')) {
        array_push($grammar['any'], ...$lines);
    }
}

/** An expression of a list. `s=` has the texts as a test writes them, which most places within another one take. */
function expression(string $list, int $depth = 0): string
{
    global $grammar;
    // Within others, most are written.
    $list .= isset($grammar["$list="]) && (!isset($grammar[$list]) || $depth > 2 || $depth && mt_rand(0, 3)) ? '=' : '';
    $template = $grammar[$list][mt_rand(0, count($grammar[$list]) - 1)];

    return preg_replace_callback('/\{([a-zA-Z])\}/', fn ($place) => expression($place[1], $depth + 1), $template);
}

/** A value in the words of written_value() in tests/php_functions.rs. */
function written(mixed $value): string
{
    return match (true) {
        $value === null => 'null',
        is_bool($value) => $value ? 'true' : 'false',
        is_int($value) => (string) $value,
        is_float($value) => 'float '.bin2hex(pack('E', $value)),
        is_string($value) => "'".addcslashes($value, "\0..\37'\\\177..\377")."'",
        is_array($value) => '['.implode(', ', array_map(fn ($key, $item) => written($key).' => '.written($item), array_keys($value), $value)).']',
        $value instanceof \Illuminate\Support\Enumerable => written($value->all()),
        $value instanceof \DateTimeInterface => written(str_replace('.000000', '', $value->format($value->getOffset() ? 'Y-m-d H:i:s.uP' : 'Y-m-d H:i:s.u'))),
        $value instanceof \UnitEnum => written($value->value),
        $value instanceof \Closure => 'a function',
        $value instanceof \Stringable && !$value instanceof \Throwable => class_basename($value).' '.written((string) $value),
        default => class_basename($value).' '.written(get_object_vars($value)),
    };
}

/** Without the variables of this script. */
function run(): mixed
{
    return eval('return '.func_get_arg(0).';');
}

// The handler of Laravel throws what PHP warns of.
set_error_handler(fn ($level, $message) => error_reporting() & $level ? throw new \ErrorException($message) : true);
Carbon::setTestNow('2026-03-15 10:20:30');

$file = tempnam(sys_get_temp_dir(), 'recorded');
$out = fopen($file, 'w');
$seen = [];
for ($tries = 0; count($seen) < $count && $tries < $count * 3; $tries++) {
    $code = expression('any');
    if (isset($seen[$code])) {
        continue;
    }
    $seen[$code] = true;
    // Str keeps what it gave: of false, the same as of '0'.
    \Illuminate\Support\Str::flushCache();
    try {
        $answer = written(run($code));
    } catch (\ParseError $error) {
        // Two operators that need parentheses, as in `1 <=> 2 <=> 3`.
        continue;
    } catch (\Throwable $error) {
        $answer = 'throws '.$error::class.' '.addcslashes($error->getMessage(), "\0..\37\177..\377");
    }
    fwrite($out, "$code\t$answer\n");
}
fclose($out);
echo "php migration/record.php $seed $count\n";

chdir(__DIR__.'/..');
$answers = "$file.answers";
putenv("RECORDED=$file");
putenv("ANSWERS=$answers");
passthru('cargo test --quiet --locked --test php_functions -- --ignored --exact the_evaluator_gives_what_was_recorded >&2', $status);
if ($status !== 0) {
    fwrite(STDERR, "The evaluator stopped before the end\n");
    unlink($file);
    @unlink($answers);
    exit(1);
}

$told = ['right' => 0, 'needs PHP' => 0, 'wrong' => 0];
foreach (file($answers, FILE_IGNORE_NEW_LINES) as $line) {
    [$kind, $code, $php, $rust] = explode("\t", $line);
    $told[$kind]++;
    if ($kind === 'wrong') {
        $difference = "\n$code\n    PHP:       $php\n    evaluator: $rust\n";
        echo preg_replace_callback('/\bfloat ([0-9a-f]{16})\b/', fn ($float) => var_export(unpack('E', hex2bin($float[1]))[1], true), $difference);
    }
}
echo "\n", array_sum($told), " expressions of the seed $seed: $told[right] right, {$told['needs PHP']} need PHP, $told[wrong] wrong\n";
unlink($file);
if ($given) {
    $isWhole = copy($answers, $given);
}
unlink($answers);
exit($told['wrong'] ? 1 : 0);

__halt_compiler();
## s= texts
''
'0'
'a'
'abc'
'Hello World'
'hello world'
'foo_bar'
'fooBar'
'FooBar'
'foo-bar-baz'
'user@example.com'
'  padded text '
'10'
'9'
'1.50'
'-5'
'1e3'
'ñandú'
'Árbol'
'日本語'
'😀 ok'
"line\nbreak"
'a,b,,c'
'a.b.c'
'https://example.com/a/b?x=1&y=2#z'
'/api/v1/users/5'
'2026-01-31'
'App\\Models\\User'
'<b>"Tom" & \'Jerry\'</b>'
'users'
'child'
'Invoice #0042'
## w= words and marks
'a'
'b'
'o'
' '
'-'
'_'
','
'.'
'/'
'foo'
'World'
'ñ'
''
'l'
## n= integers
0
1
2
3
5
10
-1
-3
255
1000
## u= sizes
1
2
3
4
6
12
## f= numbers
0
1
7
-2
0.0
1.0
0.5
-1.5
2.675
1234.567
1234567.891
0.1
100
1e10
## b= conditions
true
false
## x= scalars
null
true
false
0
1
-1
7
1.5
0.0
''
'0'
'1'
'7'
'abc'
'1.5'
' 1'
'a'
## l= lists
[]
[1, 2, 3]
[3, 1, 2]
['b', 'a', 'c']
[1, 1, 2]
['1', 1, 1.0]
[null, 0, '']
[5]
['x', 'y']
[1.5, 2.5]
[[1, 2], [3]]
['a', 'B', 'c', 'A']
['10', '9', '2']
[10, 9, 2, 33]
['img12', 'img10', 'img2', 'IMG1']
[0, 1, false, true]
['apple', 'pear', 'fig']
## m= maps
[]
['a' => 1, 'b' => 2]
['b' => 2, 'a' => 1, 'c' => null]
['name' => 'Ana', 'age' => 30]
['a' => ['b' => ['c' => 1]], 'd' => []]
['a.b' => 1, 'a' => ['b' => 2]]
['x' => 'y', 5 => 'z', 'w']
[3 => 'c', 1 => 'a']
['user' => ['name' => 'Ana', 'tags' => ['x', 'y']], 'id' => 7]
['a' => 0, 'b' => '', 'c' => false]
['price' => 9.99, 'qty' => 3]
## r= rows
[['id' => 1, 'name' => 'Ana', 'price' => 10], ['id' => 2, 'name' => 'Bob', 'price' => 5.5], ['id' => 3, 'name' => 'ana', 'price' => 10]]
[['id' => 1, 'name' => 'B', 'on' => true], ['id' => 2, 'name' => 'A', 'on' => false]]
[['id' => 5, 'team' => ['id' => 1]], ['id' => 6, 'team' => ['id' => 2]], ['id' => 7, 'team' => null]]
[['id' => 1, 'name' => null], ['id' => '1', 'name' => 'x']]
[['type' => 'a', 'id' => 3], ['type' => 'b', 'id' => 4], ['type' => 'a', 'id' => 5]]
[]
## k= keys
'a'
'b'
'name'
'id'
0
1
5
'missing'
## p= paths
'a'
'a.b'
'a.b.c'
'user.name'
'user.tags.0'
'user.tags.*'
'name'
'id'
'0'
'x.y'
'missing'
## y= columns
'id'
'name'
'price'
'type'
'team.id'
'missing'
## d= dates
\Carbon\Carbon::parse('2026-01-31')
\Carbon\Carbon::parse('2026-03-15 10:20:30')
\Carbon\Carbon::parse('2024-02-29 23:59:59')
\Carbon\CarbonImmutable::parse('2025-12-31 12:00')
\Illuminate\Support\Carbon::parse('2026-06-01T08:30:00Z')
now()
today()
\Carbon\Carbon::parse('2026-03-14 00:00:00.123456')
## g= dates as texts
'2026-01-31'
'2026-03-15 10:20:30'
'2024-02-29 23:59:59'
'2025-12-31T12:00:00Z'
'tomorrow'
'-1 week'
'2026-03-15'
## h= formats of dates
'Y-m-d'
'd/m/Y H:i'
'D, d M Y'
'l jS F Y'
'H:i:s.u'
'c'
'U'
'N W t L z'
## c= collections
collect([1, 2, 3])
collect({l})
collect({m})
collect({r})
## t= fluent texts
str({s})
\Illuminate\Support\Str::of({s})
## q= conditions of an item
fn ($v) => $v > 1
fn ($v) => (bool) $v
fn ($v, $k) => $k !== 'a'
fn ($v, $k) => $k === 0
fn ($v) => is_int($v)
fn ($v) => is_string($v) && strlen($v) > 1
## e= changes of an item
fn ($v) => $v
fn ($v, $k) => [$k, $v]
fn ($v, $k) => $k
fn ($v) => is_numeric($v) ? $v * 2 : $v
fn ($v) => json_encode($v)
fn ($v) => gettype($v)
## o= orders of two items
fn ($a, $b) => $a <=> $b
fn ($a, $b) => $b <=> $a
fn ($a, $b) => strcmp((string) json_encode($a), (string) json_encode($b))
## z= patterns
'/a/'
'/[a-z]+/i'
'/\d+/'
'/^(\w+)[ -](\w+)$/'
'/(?<first>\w)(\w)?/'
'/\s+/'
'/[^a-z0-9]+/i'
'/ñ|o/u'
## s functions that give a text
{s}
strtoupper({s})
strtolower({s})
ucfirst({s})
lcfirst({s})
ucwords({s})
ucwords({s}, {w})
trim({s})
trim({s}, {w})
ltrim({s}, '0')
rtrim({s}, '/')
rtrim({s})
strrev({s})
str_repeat({s}, {u})
str_replace({w}, {w}, {s})
str_replace(['a', 'b'], ['1'], {s})
str_ireplace({w}, {w}, {s})
substr({s}, {n})
substr({s}, {n}, {n})
substr_replace({s}, {w}, {n}, {n})
mb_substr({s}, {n}, {n})
mb_strtoupper({s})
mb_strtolower({s})
mb_convert_case({s}, MB_CASE_TITLE)
str_pad({s}, 12, '*', STR_PAD_LEFT)
str_pad({s}, {u})
mb_str_pad({s}, 12, '-', STR_PAD_BOTH)
wordwrap({s}, 5, "\n", true)
nl2br({s})
strip_tags({s})
addslashes({s})
stripslashes({s})
htmlspecialchars({s})
bcadd('{n}', '3.75', 2)
bcsub('12.345', '{n}', 1)
bcmul('-{u}.05', '{u}', 3)
bcdiv('{n}', '7', 5)
bcmod('{n}', '3.2', 2)
bccomp('{n}', '{u}.10', 1)
escapeshellarg({s})
var_export({s}, true)
var_export([{s}, 'k' => [{s}, true, null]], true)
str_getcsv({s})
str_getcsv('"' . {s} . '", x,"a ""b"""')
bin2hex(pack('nNVCJ', {u}, {u}, 7, 65, {u}))
sha1({s}, true)
(function () { $h = fopen('php://memory', 'w+'); fputcsv($h, [{s}, {s}, 1]); fputcsv($h, ['a', {s}]); rewind($h); $r = []; while (($l = fgetcsv($h)) !== false) { $r[] = $l; } rewind($h); return [$r, stream_get_contents($h)]; })()
array_slice([{s}, {s}, 'c'], offset: 1, preserve_keys: true)
number_format(num: 1234.5, decimals: 2, thousands_separator: {s})
filter_var({s}, FILTER_VALIDATE_EMAIL)
filter_var({s} . '@' . {s} . '.com', FILTER_VALIDATE_EMAIL)
filter_var({s}, FILTER_VALIDATE_BOOLEAN, FILTER_NULL_ON_FAILURE)
filter_var({s}, FILTER_VALIDATE_INT)
htmlspecialchars({s}, ENT_QUOTES | ENT_XML1)
htmlspecialchars({s}, ENT_QUOTES, 'UTF-8')
htmlspecialchars({s}, ENT_COMPAT | ENT_HTML5, 'UTF-8', true)
htmlspecialchars({s}, ENT_NOQUOTES)
mb_trim({s})
mb_ltrim("\u{3000}\t" . {s})
mb_rtrim({s} . "\u{a0}\n")
bin2hex(hash('sha256', {s}, true))
base64_encode(hash('md5', {s}, true))
htmlentities({s})
html_entity_decode('&lt;' . {s} . '&amp;&eacute;')
e({s})
md5({s})
sha1({s})
hash('sha256', {s})
hash('xxh3', {s})
hash_hmac('sha256', {s}, 'key')
base64_encode({s})
bin2hex({s})
urlencode({s})
rawurlencode({s})
urldecode({s})
http_build_query({m})
http_build_query(['a' => {s}, 'b' => [{x}, {n}]])
strtr({s}, 'abc', 'xyz')
strtr({s}, ['a' => 'x', 'Hello' => 'Bye'])
strstr({s}, {w}, true)
strstr({s}, {w})
strrchr({s}, '/')
implode({w}, {l})
implode(', ', array_keys({m}))
join('-', [{s}, {n}])
sprintf('%s-%05d', {s}, {n})
sprintf('%.2f', {f})
sprintf('%05.1f|%-8s|%+d|%x', {f}, {s}, {n}, {u})
sprintf('%\'010d %b %o %X %c', {n}, {u}, {u}, {u}, 65)
sprintf('%2$s %1$s', {s}, {n})
number_format({f})
number_format({f}, 2)
number_format({f}, 2, ',', '.')
number_format({f}, 0, '', ' ')
json_encode({v})
json_encode({m}, JSON_PRETTY_PRINT)
json_encode({s}, JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES)
json_encode([{s}, {f}, {d}])
json_encode({c})
json_encode({t})
json_encode(str({s})->toHtmlString())
json_encode((object) {m})
serialize({v})
var_export({v}, true)
print_r({x}, true)
gettype({v})
get_debug_type({v})
(string) {x}
strval({f})
{s} . {n}
{s} . {f}
basename({s})
basename({s}, '.php')
dirname({s})
pathinfo('/a/b.tar.gz', PATHINFO_EXTENSION) . {s}
date('Y-m-d H:i', {n} * 86400)
gmdate('D, d M Y H:i:s', {n} * 100000)
date({h}, 1700000000)
preg_replace({z}, {w}, {s})
preg_replace({z}, '<$0>', {s})
preg_replace_callback({z}, fn ($m) => strtoupper($m[0]), {s})
preg_quote({s}, '/')
chr({u} + 64)
dechex({u} * 100)
base_convert({u} * 50, 10, 36)
decbin({u})
soundex({s})
metaphone({s})
quotemeta({s})
{s} ?: 'none'
{x} ?? 'none'
match (true) { {n} > 2 => {s}, default => 'small' }
class_basename({s})
## w words and marks, or functions that give one
\Illuminate\Support\Str::lower({w})
## j functions of Str
\Illuminate\Support\Str::after({s}, {w})
\Illuminate\Support\Str::afterLast({s}, {w})
\Illuminate\Support\Str::apa({s})
\Illuminate\Support\Str::ascii({s})
\Illuminate\Support\Str::before({s}, {w})
\Illuminate\Support\Str::beforeLast({s}, {w})
\Illuminate\Support\Str::between({s}, {w}, {w})
\Illuminate\Support\Str::betweenFirst({s}, {w}, {w})
\Illuminate\Support\Str::camel({s})
\Illuminate\Support\Str::charAt({s}, {n})
\Illuminate\Support\Str::chopStart({s}, {w})
\Illuminate\Support\Str::chopEnd({s}, {w})
\Illuminate\Support\Str::contains({s}, {w})
\Illuminate\Support\Str::contains({s}, ['A', 'o'], true)
\Illuminate\Support\Str::containsAll({s}, ['a', 'o'])
\Illuminate\Support\Str::deduplicate({s})
\Illuminate\Support\Str::doesntContain({s}, {w})
\Illuminate\Support\Str::endsWith({s}, {w})
\Illuminate\Support\Str::excerpt({s}, {w})
\Illuminate\Support\Str::finish({s}, {w})
\Illuminate\Support\Str::headline({s})
\Illuminate\Support\Str::initials({s})
\Illuminate\Support\Str::is('*o*', {s})
\Illuminate\Support\Str::is(['a*', 'foo*'], {s})
\Illuminate\Support\Str::isAscii({s})
\Illuminate\Support\Str::isJson({s})
\Illuminate\Support\Str::isUrl({s})
\Illuminate\Support\Str::isUuid({s})
\Illuminate\Support\Str::kebab({s})
\Illuminate\Support\Str::lcfirst({s})
\Illuminate\Support\Str::length({s})
\Illuminate\Support\Str::limit({s}, {u})
\Illuminate\Support\Str::limit({s}, {u}, '…')
\Illuminate\Support\Str::lower({s})
\Illuminate\Support\Str::mask({s}, '*', {n})
\Illuminate\Support\Str::mask({s}, '*', {n}, {u})
\Illuminate\Support\Str::match({z}, {s})
\Illuminate\Support\Str::matchAll({z}, {s})
\Illuminate\Support\Str::isMatch({z}, {s})
\Illuminate\Support\Str::numbers({s})
\Illuminate\Support\Str::padBoth({s}, 12, '_')
\Illuminate\Support\Str::padLeft({s}, 12)
\Illuminate\Support\Str::padRight({s}, 12, '-=')
\Illuminate\Support\Str::pascal({s})
\Illuminate\Support\Str::plural({s})
\Illuminate\Support\Str::plural('child', {n})
\Illuminate\Support\Str::position({s}, {w})
\Illuminate\Support\Str::remove({w}, {s})
\Illuminate\Support\Str::repeat({s}, {u})
\Illuminate\Support\Str::replace({w}, {w}, {s})
\Illuminate\Support\Str::replaceArray('a', ['x', 'y'], {s})
\Illuminate\Support\Str::replaceFirst({w}, {w}, {s})
\Illuminate\Support\Str::replaceLast({w}, {w}, {s})
\Illuminate\Support\Str::replaceStart({w}, {w}, {s})
\Illuminate\Support\Str::replaceEnd({w}, {w}, {s})
\Illuminate\Support\Str::reverse({s})
\Illuminate\Support\Str::singular({s})
\Illuminate\Support\Str::slug({s})
\Illuminate\Support\Str::slug({s}, '_')
\Illuminate\Support\Str::snake({s})
\Illuminate\Support\Str::snake({s}, '-')
\Illuminate\Support\Str::squish({s})
\Illuminate\Support\Str::start({s}, {w})
\Illuminate\Support\Str::startsWith({s}, {w})
\Illuminate\Support\Str::startsWith({s}, ['a', 'H'])
\Illuminate\Support\Str::studly({s})
\Illuminate\Support\Str::substr({s}, {n}, {n})
\Illuminate\Support\Str::substrCount({s}, 'a')
\Illuminate\Support\Str::swap(['a' => 'b', 'Hello' => 'Bye'], {s})
\Illuminate\Support\Str::take({s}, {n})
\Illuminate\Support\Str::title({s})
\Illuminate\Support\Str::toBase64({s})
\Illuminate\Support\Str::trim({s})
\Illuminate\Support\Str::ucfirst({s})
\Illuminate\Support\Str::ucsplit({s})
\Illuminate\Support\Str::unwrap({s}, 'a')
\Illuminate\Support\Str::upper({s})
\Illuminate\Support\Str::wordCount({s})
\Illuminate\Support\Str::words({s}, 1)
\Illuminate\Support\Str::wrap({s}, '"')
## t methods of a fluent text
{t}
{t}->append({w}, 'x')
{t}->prepend({w})
{t}->after({w})
{t}->before({w})
{t}->upper()
{t}->lower()->ucfirst()
{t}->title()
{t}->headline()
{t}->snake()
{t}->camel()
{t}->studly()
{t}->kebab()
{t}->slug()
{t}->plural()
{t}->singular()
{t}->trim()
{t}->rtrim('/')
{t}->squish()
{t}->limit({u})
{t}->replace({w}, {w})
{t}->replaceMatches({z}, '-')
{t}->substr({n}, {n})
{t}->finish('/')
{t}->start('/')
{t}->when({b}, fn ($t) => $t->append('!'))
{t}->basename()
{t}->classBasename()
{t}->mask('*', 2)
## T what else the methods of a fluent text say
{t}->doesntEndWith({w})
{t}->doesntStartWith({w})
{t}->explode({w})
{t}->split({z})
{t}->matchAll({z})
{t}->contains({w})
{t}->startsWith({w})
{t}->unless({b}, fn ($t) => $t->upper())
{t}->is('*a*')
{t}->isEmpty()
{t}->isNotEmpty()
{t}->length()
{t}->wordCount()
{t}->toString()
{t}->value()
{t}->toInteger()
{t}->toBoolean()
{t}->toHtmlString()
(string) {t}->toHtmlString()
{t}->exactly({s})
{t}->pipe('strtoupper')
{t}->pipe(fn ($t) => $t->length())
{t}->toHtmlString()->toHtml()
(string) {t}
## n functions that give an integer
{n}
strlen({s})
mb_strlen({s})
mb_convert_encoding({s}, 'ISO-8859-1', 'UTF-8')
mb_convert_encoding({s}, 'UTF-8', 'Windows-1252')
mb_convert_encoding({s}, 'UTF-16LE')
count({l})
count({m})
sizeof({l})
strpos({s}, {w})
stripos({s}, {w})
strrpos({s}, {w})
mb_strpos({s}, {w})
substr_count({s}, 'a')
str_word_count({s})
ord({s})
crc32({s})
intval({x})
intval({s}, 16)
(int) {x}
(int) {f}
abs({n})
intdiv({n}, {u})
{n} % {u}
{n} + {n}
{n} - {n}
{n} * {n}
-({n})
{n} <=> {n}
{s} <=> {s}
{x} <=> {x}
{l} <=> {l}
strcmp({s}, {s})
strncmp({s}, {s}, {u})
strcasecmp({s}, {s})
strncasecmp({s}, {s}, {u})
strnatcmp({s}, {s})
strnatcasecmp({s}, {s})
substr_compare({s}, {s}, {n})
substr_compare({s}, {s}, 0, {u}, {b})
strcmp({s}, {s}) <=> 0
strcoll({s}, {s})
version_compare('8.4.1', '8.3.' . {u})
levenshtein({s}, {s})
array_sum({l})
array_product({l})
max({n}, {n}, {n})
min({n}, {n})
max({l})
min({l})
max({x}, {x})
min({x}, {x})
strtotime('2026-02-03 04:05:06')
mktime(0, 0, 0, {u}, {n}, 2026)
preg_match({z}, {s})
preg_match_all({z}, {s})
bindec('101') + {n}
hexdec('ff') + {n}
{n} ?: 5
{n} & {u}
{n} | {u}
{n} ^ {u}
{u} << 3
## f functions that give a number
{f}
round({f})
round({f}, {u})
round({f}, -1)
floor({f})
ceil({f})
sqrt({u})
abs({f})
fmod({f}, 3)
fdiv({f}, {u})
{f} + {f}
{f} * {f}
{f} - {f}
{f} / {u}
{n} / {u}
{n} ** {u}
pow({f}, 2)
(float) {x}
floatval({s})
max({f}, {f})
min({f}, {n})
{n} + {x}
{x} * {n}
array_sum([{f}, {f}, {n}])
array_sum(array_column({r}, 'price'))
log({u})
exp({u})
pi() * {f}
round({f} / 3, 4)
## b functions that answer yes or no
{b}
{x} == {x}
{x} === {x}
{x} != {x}
{x} < {x}
{x} >= {x}
{s} == {s}
{s} < {s}
{l} == {l}
{m} == {m}
{m} === {m}
!{x}
!{l}
{b} && {x}
{x} || {b}
{b} xor {b}
isset({m}['a'])
isset({m}['a']['b'])
empty({m}['b'])
empty({x})
is_null({x})
is_int({x})
is_string({v})
is_numeric({x})
is_array({v})
is_bool({x})
is_float({f})
is_callable({x})
is_iterable({v})
is_countable({v})
is_scalar({v})
in_array({x}, {l})
in_array({x}, {l}, true)
array_key_exists({k}, {m})
array_is_list({v})
str_contains({s}, {w})
str_starts_with({s}, {w})
str_ends_with({s}, {w})
ctype_digit({s})
ctype_alpha({s})
ctype_upper({s})
checkdate({u}, {u} * 7, 2025)
filter_var({s}, FILTER_VALIDATE_EMAIL)
filter_var({s}, FILTER_VALIDATE_INT)
filter_var({x}, FILTER_VALIDATE_BOOLEAN)
filter_var({s}, FILTER_VALIDATE_URL)
json_validate({s})
blank({x})
filled({v})
blank({c})
strcmp({s}, {s}) < 0
strcmp({s}, {s}) >= 0
strcmp({s}, {s}) === 0
0 > strcmp({s}, {s})
!strcmp({s}, {s})
strcmp({s}, {s}) ? 'other' : 'same'
strncmp({s}, {s}, {u}) !== 0
array_any({l}, {q})
array_all({l}, {q})
password_verify({s}, 'x')
hash_equals({s}, {s})
is_a({c}, \Illuminate\Support\Collection::class)
{c} instanceof \Illuminate\Support\Collection
{d} instanceof \Carbon\CarbonInterface
{d} == {d}
{d} < {d}
## l functions that give an array
{l}
{r}
{m}
array_values({m})
array_keys({m})
array_keys({l}, 1)
array_merge({l}, {l})
array_merge({m}, {m})
array_merge_recursive({m}, {m})
array_replace({m}, {m})
array_combine(['a', 'b', 'c'], {l})
array_flip({l})
array_fill(0, {u}, {x})
array_fill_keys(['a', 'b'], {x})
array_filter({l})
array_filter({m})
array_filter({l}, {q})
array_filter({m}, fn ($k) => $k !== 'a', ARRAY_FILTER_USE_KEY)
array_filter({m}, fn ($v, $k) => $v || $k === 'b', ARRAY_FILTER_USE_BOTH)
array_map(fn ($v) => [$v], {l})
array_map('strval', [{n}, {f}])
array_map(null, {l}, {l})
array_map(fn ($a, $b) => [$a, $b], {l}, {l})
array_unique({l})
array_unique({l}, SORT_REGULAR)
array_unique({l}, SORT_STRING)
array_unique({m}, SORT_NUMERIC)
array_reverse({l})
array_reverse({m}, true)
array_slice({l}, {n})
array_slice({l}, {n}, {n})
array_slice({m}, 0, {u})
array_slice({l}, 1, null, true)
array_column({r}, 'name')
array_column({r}, 'name', 'id')
array_column({r}, null, 'id')
array_chunk({l}, 2)
array_chunk({m}, 2, true)
array_pad({l}, 5, 0)
array_pad({l}, -4, 'p')
array_diff({l}, {l})
array_diff({m}, {l})
array_diff_key({m}, {m})
array_diff_assoc({m}, {m})
array_udiff({l}, {l}, {o})
array_intersect({l}, {l})
array_intersect_key({m}, {m})
array_intersect_assoc({m}, {m})
array_count_values({l})
array_change_key_case({m}, CASE_UPPER)
range(0, {u})
range({u}, -3)
range(0, 10, {u})
range('a', 'e')
range(0, 1, 0.25)
explode({w}, {s})
explode(',', {s}, {n})
str_split({s}, 3)
mb_str_split({s})
preg_split({z}, {s})
preg_split({z}, {s}, -1, PREG_SPLIT_NO_EMPTY)
preg_grep({z}, ['a', 'b1', '22'])
str_getcsv({s})
pathinfo({s})
json_decode('{"a":{"b":[1,2.0,null]},"c":"é"}', true)
json_decode(json_encode({m}), true)
unserialize(serialize({l}))
(array) {x}
[...{l}, ...{l}]
{l} + {l}
{m} + ['z' => {x}]
iterator_to_array(new ArrayIterator({l}))
array_flip(array_keys({m}))
## L what else the functions of arrays say
array_search({x}, {l})
array_search({x}, {l}, true)
array_key_first({m})
array_key_last({l})
array_reduce({l}, fn ($c, $v) => $c . json_encode($v), '')
array_find({l}, {q})
array_find_key({l}, {q})
sscanf('12 apples', '%d %s')
parse_url({s})
parse_url({s}, PHP_URL_PATH)
json_decode({s}, true)
json_decode('{"a":1}')
[...{m}, 'a' => 5]
{m}['a']
{m}['a'] ?? {x}
{m}['a']['b'] ?? 'none'
{l}[0]
{l}[{n}] ?? null
{s}[0]
{s}[-1] ?? 'none'
head({l})
last({l})
## a functions of Arr
\Illuminate\Support\Arr::accessible({v})
\Illuminate\Support\Arr::add({m}, 'z', {x})
\Illuminate\Support\Arr::collapse([{l}, {l}])
\Illuminate\Support\Arr::crossJoin([1, 2], {l})
\Illuminate\Support\Arr::divide({m})
\Illuminate\Support\Arr::dot({m})
\Illuminate\Support\Arr::dot({m}, 'x.')
\Illuminate\Support\Arr::undot(['a.b' => 1, 'a.c' => {x}])
\Illuminate\Support\Arr::every({l}, {q})
\Illuminate\Support\Arr::some({l}, {q})
\Illuminate\Support\Arr::except({m}, {k})
\Illuminate\Support\Arr::except({m}, ['a', 'b'])
\Illuminate\Support\Arr::exists({m}, {k})
\Illuminate\Support\Arr::first({l})
\Illuminate\Support\Arr::first({l}, {q}, 'none')
\Illuminate\Support\Arr::last({l}, {q})
\Illuminate\Support\Arr::flatten({m})
\Illuminate\Support\Arr::flatten({l}, 1)
\Illuminate\Support\Arr::from({c})
\Illuminate\Support\Arr::get({m}, {p})
\Illuminate\Support\Arr::get({m}, {p}, {x})
\Illuminate\Support\Arr::get({m}, {k}, fn () => 'lazy')
\Illuminate\Support\Arr::has({m}, {p})
\Illuminate\Support\Arr::hasAny({m}, ['z', {p}])
\Illuminate\Support\Arr::hasAll({m}, ['a', {p}])
\Illuminate\Support\Arr::isAssoc({v})
\Illuminate\Support\Arr::isList({m})
\Illuminate\Support\Arr::join({l}, ', ', ' and ')
\Illuminate\Support\Arr::keyBy({r}, {y})
\Illuminate\Support\Arr::map({m}, {e})
\Illuminate\Support\Arr::mapWithKeys({r}, fn ($r) => [$r['id'] => $r['name'] ?? null])
\Illuminate\Support\Arr::mapSpread([[1, 2], [3, 4]], fn ($a, $b) => $a + $b)
\Illuminate\Support\Arr::only({m}, ['a', 'name'])
\Illuminate\Support\Arr::partition({l}, {q})
\Illuminate\Support\Arr::pluck({r}, {y})
\Illuminate\Support\Arr::pluck({r}, {y}, 'id')
\Illuminate\Support\Arr::prepend({l}, {x})
\Illuminate\Support\Arr::prepend({m}, {x}, 'z')
\Illuminate\Support\Arr::prependKeysWith({m}, 'x_')
\Illuminate\Support\Arr::query({m})
\Illuminate\Support\Arr::reject({l}, {q})
\Illuminate\Support\Arr::select({r}, ['id', 'name'])
\Illuminate\Support\Arr::sole([{x}])
\Illuminate\Support\Arr::sort({l})
\Illuminate\Support\Arr::sort({r}, 'name')
\Illuminate\Support\Arr::sortDesc({l})
\Illuminate\Support\Arr::sortRecursive({m})
\Illuminate\Support\Arr::take({l}, {n})
\Illuminate\Support\Arr::toCssClasses(['a', 'b' => {b}, 'c' => {b}])
\Illuminate\Support\Arr::where({m}, {q})
\Illuminate\Support\Arr::whereNotNull({l})
\Illuminate\Support\Arr::wrap({v})
data_get({m}, {p})
data_get({m}, {p}, 'default')
data_get({r}, '*.id')
data_get({r}, '*.team.id')
data_get({r}, '0.name', {x})
data_has({m}, {p})
value({x})
value(fn () => {s})
with({n}, fn ($v) => $v + 1)
when({b}, {s}, 'other')
tap({l}, fn ($v) => null)
transform({x}, fn ($v) => [$v], 'none')
optional(null)?->name
optional({m})['a']
throw_if(false, 'no') ?? {x}
rescue(fn () => {n}, 5)
retry(1, fn () => {n})
once(fn () => {s})
## v anything
{s}
{f}
{n}
{x}
{l}
{m}
{r}
## c methods of a collection
{c}
{c}->chunk(2)
{c}->chunkWhile(fn ($v, $k, $chunk) => $v === $chunk->last())
collect([{l}, {l}])->collapse()
{c}->concat({l})
{c}->countBy()
collect({r})->countBy({y})
collect([1, 2])->crossJoin({l})
{c}->diff({l})
{c}->diffKeys({m})
{c}->diffAssoc({m})
collect({m})->dot()
{c}->duplicates()
{c}->each(fn ($v) => $v)
{c}->except(['a', 'b'])
{c}->except({k})
{c}->filter()
{c}->filter({q})
{c}->flatMap(fn ($v) => [$v, $v])
{c}->flatten()
{c}->flatten(1)
{c}->flip()
{c}->forPage({u}, 2)
collect({r})->groupBy({y})
collect({r})->groupBy(fn ($r) => $r['id'] % 2)
collect({r})->groupBy({y}, true)
{c}->intersect({l})
{c}->intersectByKeys({m})
collect({r})->keyBy({y})
{c}->keys()
{c}->map({e})
{c}->map({e})->values()
collect({r})->mapWithKeys(fn ($r) => [$r['id'] => $r])
collect({r})->mapToGroups(fn ($r) => [$r['id'] => 1])
collect([[1, 2], [3, 4]])->mapSpread(fn ($a, $b) => $a * $b)
{c}->merge({l})
{c}->merge({m})
{c}->mergeRecursive({m})
{c}->nth(2)
{c}->only(['a', 'name', 0])
{c}->pad(5, null)
{c}->partition({q})
collect({r})->pluck({y})
collect({r})->pluck({y}, 'id')
collect({r})->pluck('id', {y})
{c}->prepend({x})
{c}->prepend({x}, 'z')
{c}->push({x})
{c}->put('z', {x})
{c}->reject({q})
{c}->reject({x})
{c}->replace({m})
{c}->reverse()
{c}->reverse()->values()
{c}->select(['id'])
{c}->skip({n})
{c}->skipWhile({q})
{c}->slice({n}, {u})
{c}->sliding(2)
{c}->multiply(2)
{c}->sort()
{c}->sort()->values()
{c}->sort({o})->values()
collect({r})->sortBy({y})
collect({r})->sortBy({y})->pluck('id')
collect({r})->sortByDesc({y})->values()
collect({r})->sortBy([['name', 'asc'], ['id', 'desc']])
collect({r})->sortBy(fn ($r) => -$r['id'])
{c}->sortDesc()
{c}->sortKeys()
{c}->sortKeysDesc()
{c}->splice(1)
{c}->split(2)
{c}->splitIn(2)
{c}->take({n})
{c}->takeUntil({q})
{c}->takeWhile({q})
{c}->tap(fn ($c) => $c->count())
{c}->transform({e})
collect(['a.b' => 1])->undot()
{c}->union({m})
{c}->unique()
{c}->unique()->values()
collect({r})->unique({y})
{c}->uniqueStrict()
{c}->unless({b}, fn ($c) => $c->push(1))
{c}->values()
{c}->when({b}, fn ($c) => $c->push(1))
collect({r})->where({y}, 1)
collect({r})->where('price', '>=', {n})
collect({r})->where('name', '!=', null)
collect({r})->whereStrict('id', 1)
collect({r})->whereBetween('id', [1, 2])
collect({r})->whereIn('id', [1, '3'])
collect({r})->whereNotIn('id', [1])
collect({r})->whereNull({y})
collect({r})->whereNotNull({y})
{c}->whereInstanceOf(\stdClass::class)
{c}->zip({l})
\Illuminate\Support\Collection::times({u}, fn ($n) => $n * 2)
\Illuminate\Support\Collection::wrap({v})
## C what else the methods of a collection say
{c}->last(fn ($v) => $v > 1, 7)
{c}->hasSole()
{c}->containsManyItems()
{c}->all()
{c}->toArray()
{c}->avg()
collect({r})->avg('price')
{c}->contains({x})
{c}->contains({q})
collect({r})->contains({y}, 1)
{c}->containsStrict({x})
{c}->containsOneItem()
{c}->count()
{c}->doesntContain({x})
{c}->every({q})
{c}->first()
{c}->first({q})
{c}->first({q}, 'none')
collect({r})->firstWhere({y}, 1)
collect({r})->firstWhere('price', '>', 5)
{c}->forget('a')
{c}->get({k})
{c}->get({k}, {x})
collect({r})->groupBy('type')->map->count()
{c}->has({k})
{c}->hasAny(['a', {k}])
{c}->implode(',')
collect({r})->implode('name', ', ')
{c}->implode(fn ($v) => json_encode($v), '|')
{c}->isEmpty()
{c}->isNotEmpty()
{c}->join(', ', ' and ')
{c}->last()
{c}->last({q})
collect({r})->map->id
{c}->max()
collect({r})->max({y})
{c}->min()
collect({r})->min({y})
collect({l})->median()
collect({l})->mode()
{c}->percentage({q})
{c}->pipe(fn ($c) => $c->count())
{c}->pop()
{c}->pull('a')
{c}->reduce(fn ($c, $v) => $c . json_encode($v), '>')
{c}->reduce(fn ($c, $v, $k) => $c . $k)
{c}->search({x})
{c}->search({q})
{c}->shift()
{c}->sole({q})
{c}->some({q})
collect({l})->sum()
collect({r})->sum('price')
collect({r})->sum(fn ($r) => $r['id'])
{c}->toJson()
{c}->toJson(JSON_PRETTY_PRINT)
{c}->whenEmpty(fn ($c) => ['empty'])
(string) {c}
## d methods of a date
{d}
\Carbon\Carbon::parse({g})
\Carbon\CarbonImmutable::parse({g})
\Carbon\Carbon::create(2026, {u}, {u}, 10)
\Carbon\Carbon::createFromFormat('Y-m-d H:i', '2026-02-03 04:05')
\Carbon\Carbon::createFromFormat('d/m/Y', '03/02/2026')->startOfDay()
\Carbon\Carbon::createFromTimestamp({n} * 1000)
{d}->addDay()
{d}->addWeekday()
{d}->subWeekdays({n})
{d}->setMonth({u})
{d}->setYear(2028)
{d}->setHour({u})
{d}->setMinute({n})
{d}->second({n})
{d}->firstOfQuarter()
{d}->firstOfYear()
{d}->lastOfYear()
{d}->previous('monday')
{d}->modify('last friday')
{d}->modify('last day of this month')
{d}->modify('noon')
{d}->addDays({n})
{d}->subDays({n})
{d}->addMonth()
{d}->addMonths({n})
{d}->subMonth()
{d}->addMonthNoOverflow()
{d}->subMonthsNoOverflow({n})
{d}->addYear()
{d}->subYears({n})
{d}->addWeeks({n})
{d}->addWeekdays({u})
{d}->addHours({n})
{d}->subMinutes({n})
{d}->addSeconds({n})
{d}->addMinutes(90)
{d}->addQuarter()
{d}->add('3 days')
{d}->sub('1 month')
{d}->startOfDay()
{d}->endOfDay()
{d}->startOfWeek()
{d}->endOfWeek()
{d}->startOfMonth()
{d}->endOfMonth()
{d}->startOfQuarter()
{d}->endOfQuarter()
{d}->startOfYear()
{d}->endOfYear()
{d}->startOfHour()
{d}->endOfHour()
{d}->endOfMinute()
{d}->endOfMonth()->startOfDay()
{d}->firstOfMonth()
{d}->lastOfMonth()
{d}->setTime({u}, {u})
{d}->setTime({u}, 30, 15)
{d}->setTimeFromTimeString('08:15')
{d}->setDate(2026, {u}, {u})
{d}->setDay({u})
{d}->day({u})
{d}->month({u})
{d}->year(2030)
{d}->hour({u})
{d}->modify('+1 day')
{d}->modify('first day of next month')
{d}->modify('next monday')
{d}->next('friday')
{d}->copy()->addDay()
{d}->toImmutable()
{d}->setTimezone('Europe/Madrid')
{d}->tz('America/New_York')
{d}->utc()
{d}->min({d})
{d}->max({d})
## D what else the methods of a date say
{d}->translatedFormat('D j M Y')
[{d}->isTuesday(), {d}->isWednesday(), {d}->isThursday(), {d}->isFriday(), {d}->isSaturday()]
{d}->isCurrentDay()
{d}->englishMonth
{d}->diffInQuarters({d})
{d}->format({h})
{d}->toDateString()
{d}->toDateTimeString()
{d}->toTimeString()
{d}->toTimeString('minute')
{d}->toDateTimeString('minute')
{d}->toIso8601String()
{d}->toIso8601ZuluString()
{d}->toAtomString()
{d}->toRfc3339String()
{d}->toRfc2822String()
{d}->toJSON()
{d}->toISOString()
{d}->jsonSerialize()
{d}->toFormattedDateString()
{d}->toDayDateTimeString()
{d}->toDateTimeLocalString()
{d}->isoFormat('YYYY-MM-DD')
{d}->translatedFormat('j F Y')
{d}->toArray()['year']
(string) {d}
{d} . ''
json_encode({d})
{d}->timestamp
{d}->getTimestamp()
{d}->valueOf()
{d}->year
{d}->month
{d}->day
{d}->hour
{d}->minute
{d}->micro
{d}->dayOfWeek
{d}->dayOfWeekIso
{d}->dayOfYear
{d}->weekOfYear
{d}->isoWeek()
{d}->daysInMonth
{d}->quarter
{d}->age
{d}->dayName
{d}->monthName
{d}->shortDayName
{d}->shortMonthName
{d}->englishDayOfWeek
{d}->tzName
{d}->timezoneName
{d}->diffInDays({d})
{d}->diffInDays({d}, true)
{d}->diffInHours({d})
{d}->diffInMinutes({d})
{d}->diffInSeconds({d})
{d}->diffInMonths({d})
{d}->diffInYears({d})
{d}->diffInWeeks({d})
{d}->diffForHumans()
{d}->diffForHumans({d})
{d}->diff({d})->days
{d}->eq({d})
{d}->ne({d})
{d}->gt({d})
{d}->gte({d})
{d}->lt({d})
{d}->lte({d})
{d}->equalTo({d})
{d}->between({d}, {d})
{d}->isAfter({d})
{d}->isBefore({d})
{d}->isPast()
{d}->isFuture()
{d}->isToday()
{d}->isTomorrow()
{d}->isYesterday()
{d}->isWeekend()
{d}->isWeekday()
{d}->isMonday()
{d}->isSunday()
{d}->isSameDay({d})
{d}->isSameMonth({d})
{d}->isSameYear({d})
{d}->isCurrentMonth()
{d}->isCurrentYear()
{d}->isLastOfMonth()
{d}->isLeapYear()
{d}->isStartOfDay()
{d}->isEndOfDay()
{d}->isValid()
{d}->setTimezone('Asia/Tokyo')->toDateTimeString()
{d}->tz('America/New_York')->format('D, d M Y H:i:s P')
{d}->timezone('Europe/Madrid')->toIso8601String()
{d}->setTimezone('Asia/Tokyo')->hour
{d}->setTimezone('Asia/Tokyo')->setTimezone('UTC')
{d}->setTimezone('America/New_York')->isWeekend()
{d}->parse('2026-02-28 10:00')
substr((string) \Illuminate\Support\Str::uuid7({d}), 0, 15)
{d} <=> {d}
[{d}, {d}]
['at' => {d}->endOfDay()]
## P statements
(function () { $list = {l}; sort($list); return $list; })()
(function () { $list = {l}; rsort($list); return $list; })()
(function () { $map = {m}; asort($map); return $map; })()
(function () { $map = {m}; ksort($map); return $map; })()
(function () { $map = {m}; krsort($map); return $map; })()
(function () { $list = {l}; usort($list, {o}); return $list; })()
(function () { $list = {l}; usort($list, fn ($a, $b) => strcmp((string) json_encode($a), 'b')); return count($list); })()
(function () { $map = {m}; uasort($map, {o}); return $map; })()
(function () { $map = {m}; uksort($map, fn ($a, $b) => strcmp((string) $a, (string) $b)); return $map; })()
(function () { $list = {l}; natsort($list); return $list; })()
(function () { $list = {l}; natcasesort($list); return $list; })()
(function () { $list = {l}; $n = array_push($list, {x}); return [$n, $list]; })()
(function () { $list = {l}; $n = array_pop($list); return [$n, $list]; })()
(function () { $list = {l}; $n = array_shift($list); return [$n, $list]; })()
(function () { $list = {l}; array_unshift($list, {x}); return $list; })()
(function () { $list = {l}; $cut = array_splice($list, {n}, {u}, ['new']); return [$cut, $list]; })()
(function () { $order = strcmp({s}, {s}); return $order < 0; })()
(function () { $order = strcmp({s}, {s}); return $order; })()
(function () { $order = strcmp({s}, {s}); return $order === 0 ? 'same' : ($order > 0 ? 'after' : 'before'); })()
(function () { if (strcmp({s}, {s})) { return 'other'; } return 'same'; })()
(function () { $total = 0; foreach ({l} as $i => $v) { $total += is_numeric($v) ? $v : $i; } return $total; })()
(function () { $out = []; foreach ({m} as $k => $v) { $out[] = "$k:" . json_encode($v); } return $out; })()
(function () { $out = ''; for ($i = 0; $i < {u}; $i++) { if ($i === 2) { continue; } $out .= $i; } return $out; })()
(function () { $map = {m}; $map['a']['new'] = {x}; return $map; })()
(function () { $map = {m}; $map['z'] ??= {x}; $map['z'] ??= 5; return $map; })()
(function () { $map = {m}; unset($map['a'], $map['none']); $map[] = 1; return $map; })()
(function () { [$a, $b] = [{x}, {s}]; [$a, $b] = [$b, $a]; return [$a, $b]; })()
(function () { ['id' => $id, 'name' => $name] = ['id' => {n}, 'name' => {s}]; return "$name-{$id}"; })()
(function () { $n = {n}; $n += 2; $n *= 3; $n .= 'x'; return $n; })()
(function () { $n = {n}; return [$n++, ++$n, $n--, --$n]; })()
(function () { $x = {x}; return match ($x) { null => 'null', 0, 1 => 'number', 'a', 'abc' => 'text', default => 'other' }; })()
(function () { $x = {x}; switch ($x) { case 'a': return 1; case 0: return 2; default: return 3; } })()
(function () { try { throw new \RuntimeException({s}, {n}); } catch (\Exception $e) { return [$e->getMessage(), $e->getCode()]; } })()
(function () { try { return intdiv(1, 0); } catch (\DivisionByZeroError $e) { return $e->getMessage(); } })()
(function () { $f = fn (string $a, int ...$rest) => $a . array_sum($rest); return $f({s}, 1, {n}); })()
(function () { $f = fn (?string $a = null, int $b = 2) => [$a, $b]; return [$f(), $f(b: {n}), $f({s})]; })()
(function () { $o = (object) ['a' => {x}]; $o->b = {s}; return $o; })()
(function () { $o = (object) ['a' => {x}]; return [isset($o->a), $o->c ?? 'none', property_exists($o, 'a')]; })()
(function () { $d = {d}; $d->addDay(); return $d; })()
(function () { $d = {d}; $e = $d->copy()->endOfDay(); return [$d, $e]; })()
(function () { $d = {d}; $e = $d->endOfMonth(); return $e->diffInDays($d); })()
(function () { $c = {c}; $c->push(1); return $c; })()
(function () { $c = {c}; $c->put('z', 1); $c->forget('a'); return $c->all(); })()
(function () { $s = {s}; $s[0] = 'X'; return $s; })()
(function () { $i = 0; while (true) { if (++$i > {u}) { break; } } return $i; })()
(function () { preg_match({z}, {s}, $m); return $m; })()
(function () { preg_match_all({z}, {s}, $m); return $m; })()
(function () { try { throw (new \Illuminate\Database\Eloquent\ModelNotFoundException)->setModel({s}, {l}); } catch (\RuntimeException $e) { return $e->getMessage(); } })()
(function () { return {n}; })->bindTo(null)()
(function () { parse_str('a=1&b[]=2&b[]=3&c[x]=' . {n}, $out); return $out; })()
(function () { static $n = 0; $n++; return $n; })()
(function () { $keys = array_map(fn ($r) => $r['id'], {r}); sort($keys); return implode(',', $keys); })()
