<?php
// Where an application keeps its models and its factories: any folder that Composer loads, its modules and the
// models of packages that it uses.
use Illuminate\Database\Eloquent\Factories\Factory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\Relation;

trait Found
{
    private array $classes = [];     // class of the application => [its file, its parent, the names that the file imports]
    private array $makers = [];      // model => its factory's class
    public array $spare = [];        // model => other factories of it

    // Whether a file is the application's own and not a package's.
    private function own(string $file): bool
    {
        $file = realpath($file) ?: $file;
        return str_starts_with($file, $this->root.'/') && !str_starts_with($file, $this->vendor.'/');
    }

    // Code that may be read as the application's: its own and its packages', and not Laravel's.
    private function open(string $file): bool
    {
        $file = realpath($file) ?: $file;
        return $this->own($file) || str_starts_with($file, $this->vendor.'/') && !preg_match('~/vendor/(?:laravel|illuminate|symfony|nesbot)/~', $file);
    }

    private function mine(string $class): bool
    {
        return (class_exists($class) || enum_exists($class) || trait_exists($class)) && ($file=(new ReflectionClass($class))->getFileName()) && $this->own($file);
    }

    // The classes that the application's own folders declare, without loading them.
    private function index(): void
    {
        $folders = $files = $prefixed = []; $loaders = array_values(Composer\Autoload\ClassLoader::getRegisteredLoaders());
        // The loader that the application adds by itself, as some modules do.
        foreach (spl_autoload_functions() as $one) if (is_array($one) && $one[0] instanceof Composer\Autoload\ClassLoader && !in_array($one[0], $loaders, true)) $loaders[] = $one[0];
        foreach ($loaders as $loader) {
            foreach ([['',$loader->getFallbackDirsPsr4()],...array_map(null, array_keys($loader->getPrefixesPsr4()), $loader->getPrefixesPsr4())] as [$prefix,$paths]) foreach ($paths as $path) if ($path=realpath($path)) {
                // One that holds the whole project says little: there a class is where its name says.
                if (str_starts_with($this->root.'/', $path.'/')) { $prefixed[] = [$prefix,$path]; $folders[$this->root] ??= false; }
                elseif ($this->own("$path/x")) $folders[$path] = true;
            }
            foreach ($loader->getPrefixes() as $paths) foreach ($paths as $path) if (($path=realpath($path)) && $path!==$this->root && $this->own("$path/x")) $folders[$path] = true;
            foreach ($loader->getClassMap() as $class=>$file) if ($this->own((string)$file)) $files[realpath($file) ?: $file] = true;
        }
        foreach ($folders as $folder=>$known) {
            $walk = new RecursiveCallbackFilterIterator(new RecursiveDirectoryIterator($folder, FilesystemIterator::SKIP_DOTS), static fn($one)=>!$one->isDir() || !in_array($one->getFilename(), ['node_modules','vendor','storage','.git','public','resources'], true));
            foreach (new RecursiveIteratorIterator($walk) as $file) if ($file->getExtension()==='php') { $file = realpath((string)$file); $files[$file] = $known || isset($files[$file]) && $files[$file]; }
        }
        ksort($files);
        foreach ($files as $file=>$known) {
            $text = (string)file_get_contents($file);
            // At the start of its line, or else after an attribute or another statement.
            $class = '(?:(?:final|abstract|readonly)\s+)*class\s+(\w+)(?:\s+extends\s+([\w\\\\]+))?';
            if (!preg_match("/^\\s*$class/m", $text, $of) && !preg_match("/[;{}\\]]\\s*$class/", $text, $of)) continue;
            $space = preg_match('/^(?:\s*<\?php)?\s*namespace\s+([\w\\\\]+)\s*[;{]/m', $text, $at) ? $at[1].'\\' : '';
            if (!$known && !array_any($prefixed, static fn($one)=>str_starts_with($file, $one[1].'/') && $space.$of[1]===$one[0].strtr(substr($file, strlen($one[1])+1, -4), '/', '\\'))) continue;
            $names = [];
            preg_match_all('/^\s*use\s+([\w\\\\]+)(?:\s+as\s+(\w+))?\s*;/m', $text, $uses, PREG_SET_ORDER);
            foreach ($uses as $use) $names[$use[2] ?? class_basename($use[1])] = ltrim($use[1], '\\');
            preg_match_all('/^\s*use\s+([\w\\\\]+)\\\\\{([^}]+)\}\s*;/m', $text, $uses, PREG_SET_ORDER);
            foreach ($uses as $use) foreach (explode(',', $use[2]) as $one) if (preg_match('/^\s*([\w\\\\]+)(?:\s+as\s+(\w+))?\s*$/', $one, $name)) $names[$name[2] ?? class_basename($name[1])] = "{$use[1]}\\{$name[1]}";
            $parent = $of[2] ?? null;
            if ($parent!==null) {
                $first = strtok($parent, '\\');
                $parent = $parent[0]==='\\' ? ltrim($parent, '\\') : (isset($names[$first]) ? $names[$first].substr($parent, strlen($first)) : $space.$parent);
            }
            $this->classes[$space.$of[1]] ??= [$file,$parent,$names];
        }
    }

    // The class that a file of the application declares.
    public function classOf(string $file): ?string
    {
        foreach ($this->classes as $class=>[$own]) if ($own===$file) return (string)$class;
        return null;
    }

    // The application's classes that extend one, themselves or by others.
    private function children(string $base): array
    {
        $known = [];
        $is = function (string $class) use (&$is, &$known, $base): bool {
            if (isset($known[$class])) return $known[$class];
            $known[$class] = false;
            if (isset($this->classes[$class])) return $known[$class] = $this->classes[$class][1]!==null && $is($this->classes[$class][1]);
            try { return $known[$class] = is_a($class, $base, true); } catch (Throwable) { return false; }
        };
        return array_values(array_filter(array_map(strval(...), array_keys($this->classes)), $is));
    }

    // [class => its file], those of app/Models first.
    private function models(): array
    {
        $own = $names = [];
        foreach ($this->children(Model::class) as $class) {
            if (isset($this->failed[$class])) continue;
            try {
                if (!class_exists($class) || (new ReflectionClass($class))->isAbstract()) continue;
            } catch (Throwable $e) {
                $this->skip($class, 'model', $class, 'PHP cannot load it: '.strtok($e->getMessage(), "\n"));
                continue;
            }
            $own[$class] = $this->classes[$class][0];
        }
        $home = $this->root.'/app/Models/';
        foreach ($own as $class=>$file) if (str_starts_with($file, $home)) $names[$class] = $file;
        // A package's model that the application names, such as a role.
        foreach (Relation::morphMap() as $class) if (!isset($names[$class]) && !isset($own[$class]) && class_exists($class) && is_subclass_of($class, Model::class)) $names[$class] = null;
        ksort($names);
        ksort($own);
        $names += $own;
        // ... in its configuration, or in its code.
        $used = [];
        $config = config()->all();
        array_walk_recursive($config, static function (mixed $value) use (&$used): void { if (is_string($value) && str_contains($value, '\\') && preg_match('/^\\\\?\w+(\\\\\w+)+$/', $value)) $used[ltrim($value, '\\')] = true; });
        foreach ($this->classes as [$file,$parent,$imports]) foreach ($imports as $one) if ($one!==$parent && !isset($this->classes[$one])) $used[$one] = true;
        ksort($used);
        foreach (array_keys($used) as $class) {
            if (isset($names[$class]) || str_starts_with($class, 'Illuminate\\')) continue;
            try {
                if (!$this->eloquent($class) || (new ReflectionClass($class))->isAbstract()) continue;
            } catch (Throwable) {
                continue;
            }
            // The application's own model in its place.
            foreach (array_keys($own) as $one) if (is_subclass_of($one, $class)) continue 2;
            $names[$class] = null;
        }
        return $names;
    }

    // Whether a class that Composer finds is a model, without loading what cannot be one.
    private function eloquent(string $class): bool
    {
        if (class_exists($class, false)) return is_subclass_of($class, Model::class);
        foreach (Composer\Autoload\ClassLoader::getRegisteredLoaders() as $loader) if ($file=$loader->findFile($class)) return preg_match('/\bclass\s+'.preg_quote(class_basename($class), '/').'\s+extends\b/', (string)file_get_contents($file))===1 && is_subclass_of($class, Model::class);
        return false;
    }

    // Each model's factory: the one that PHP uses, or one that says it is of that model.
    private function makers(): void
    {
        $says = [];
        foreach ($this->children(Factory::class) as $factory) {
            try {
                if (!class_exists($factory) || (new ReflectionClass($factory))->isAbstract()) continue;
                $says[(new $factory)->modelName()][] = $factory;
            } catch (Throwable $e) {
                $this->skip($factory, 'factory', $factory, 'PHP cannot tell its model: '.strtok($e->getMessage(), "\n"));
            }
        }
        foreach ($this->models as $class=>$_) {
            $found = null;
            try { $found = method_exists($class, 'factory') && ($made=$class::factory()) instanceof Factory && $made->modelName()===$class ? $made::class : null; } catch (Throwable) {}
            $found ??= $says[$class][0] ?? null;
            // One of its name, wherever it is.
            if ($found===null && class_exists($old='Database\\Factories\\'.class_basename($class).'Factory') && ((new $old)->modelName()===$class || !isset($this->models[(new $old)->modelName()]))) $found = $old;
            if ($found===null || !$this->own((string)(new ReflectionClass($found))->getFileName())) continue;
            $this->makers[$class] = $found;
            foreach (array_diff($says[$class] ?? [], [$found]) as $other) $this->skip($class, 'factory', $other, "another factory of the model: $found is the one that PHP uses");
        }
    }

    // The PHP of a factory's own methods and of those that it inherits from the application.
    private function making(string $class): array
    {
        return isset($this->makers[$class]) ? $this->methods($this->makers[$class]) : [];
    }

    private array $classMethods = [];
    private array $methodFiles = [];

    // The methods of a class that the application wrote: its own, then those of its traits and parents.
    private function methods(string $class, bool $packages = false): array
    {
        // Accessors, relations and factory generation all look at the same declared methods.
        $key = (int)$packages;
        if (isset($this->classMethods[$class][$key])) return $this->classMethods[$class][$key];
        $type = new ReflectionClass($class);
        $found = $type->getFileName() ? $this->parse($type->getFileName(), $type->getShortName()) : [];
        foreach ($type->getMethods() as $method) {
            if (isset($found[$method->name]) || !($file = $method->getFileName())) continue;
            // Many models inherit methods from the same few framework files.
            $read = $this->methodFiles[$key][$file] ??= $packages ? $this->open($file) : $this->own($file);
            if (!$read) continue;
            foreach ($this->parse($file) as $node) if ($node->getStartLine()<=$method->getStartLine() && $node->getEndLine()===$method->getEndLine()) { $found[$method->name] = $node; break; }
        }
        return $this->classMethods[$class][$key] = $found;
    }
}
