<?php

// php casts.php APP FACTORIES: what readsNull() of factories.php says of casts, beside what PHP gives for null. It may
// say that one gives something when it gives null, never the other way around.
[, $app, $factories] = $argv;
require "$app/vendor/autoload.php";
(require "$app/bootstrap/app.php")->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
$source = file_get_contents($factories);
preg_match_all('/^use [^;]+;$/m', $source, $uses);
preg_match_all('/^function (?:sourceOf|readsNull|givesNull|isNull|holdsForNull)\(.*?^}$/ms', $source, $functions);
if (count($functions[0]) !== 5) throw new RuntimeException('The functions of factories.php have other names');

// The body of get(), whether it is known that it gives null, and what PHP gives for null.
$casts = [
    ['return $value === null ? null : strtoupper($value);', true, null],
    ['return null !== $value ? strtoupper($value) : null;', true, null],
    ['return $value ? strtoupper($value) : null;', true, null],
    ['return isset($value) ? strtoupper($value) : null;', true, null],
    ['return is_null($value) || $value === "" ? null : strtoupper($value);', true, null],
    ['return $value;', true, null],
    ['return $value ?? null;', true, null],
    ['return $value?->format("Y")->other;', true, null],
    ['if ($value === null) return null; return strtoupper($value);', true, null],
    ['if (! $value) { return null; } $value = trim($value); return $value;', true, null],
    ['if (is_string($value)) return "text"; if (blank($value)) { return; } return 1;', true, null],
    ['return isset($attributes["cents"]) ? $attributes["cents"] * 2 : null;', false, 1000],
    ['if ($value === -1) return null; return (int) ($value ?? 10);', false, 10],
    ['return $value ?: "none";', false, 'none'],
    ['return $value !== null && $value !== "" ? null : "none";', false, 'none'],
    ['if ($attributes["cents"] > 1) return "many"; return null;', false, 'many'],
    ['$value ??= "none"; return $value === null ? null : $value;', false, 'none'],
    ['return $this->of($value)?->other;', false, 'of'],
    ['foreach ([1] as $one) { return $one; } return null;', false, 1],
];
$classes = "<?php\nnamespace App\\Casts;\n";
foreach ($casts as $index => [$body]) $classes .= "class Written$index {\n    public function get(\$model, string \$key, mixed \$value, array \$attributes)\n    { $body }\n    private function of(\$value) { return (object) ['other' => 'of']; }\n}\n";
file_put_contents($file = app_path('Casts/Written.php'), $classes);
register_shutdown_function(static fn () => unlink($file));
require $file;
eval(implode("\n", $uses[0])."\n".implode("\n", $functions[0]));
foreach ($casts as $index => [$body, $known, $gives]) {
    $class = "App\\Casts\\Written$index";
    $gave = (new $class)->get(null, 'column', null, ['cents' => 500]);
    if ($gave !== $gives || readsNull($class) === $known) throw new RuntimeException("$body gives ".var_export($gave, true).', and readsNull() says '.var_export(readsNull($class), true));
}
echo count($casts)." casts\n";
