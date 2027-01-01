<?php
declare(strict_types=1);

use Illuminate\Database\Eloquent\Model;
use Illuminate\Support\Facades\Facade;

/**
 * What $ask gives when it is the same at two times, in a list; null when it is another one. It is asked with the clock of
 * each time, in each of the two languages when there are some, and where the services in $refused and the other columns of
 * a model throw.
 *
 * @param Closure(string): mixed $ask
 * @param list<string> $refused
 * @param array{string, string}|null $locales
 * @return array{mixed}|null
 */
function steady(Closure $ask, array $refused, ?array $locales = null): ?array
{
    $refuses = new class {
        public function __call(string $name, array $given): never { throw new LogicException($name); }
        public function __get(string $name): never { throw new LogicException($name); }
    };
    $app = app();
    $before = [];
    foreach ($refused as $service) if ($app->bound($service)) try { $before[$service] = $app->make($service); } catch (Throwable) {}
    $strict = Model::preventsAccessingMissingAttributes();
    $clock = Illuminate\Support\Carbon::getTestNow();
    $locale = $locales ? $app->getLocale() : null;
    $resolver = isset($before['db']) ? Model::getConnectionResolver() : null;
    try {
        foreach (array_keys($before) as $service) {
            $app->instance($service, $refuses);
            Facade::clearResolvedInstance($service);
        }
        if ($resolver) Model::unsetConnectionResolver();
        Model::preventAccessingMissingAttributes();
        $asked = [];
        foreach (['2031-02-03 04:05:06', '2042-11-17 18:19:20'] as $at => $now) {
            if ($locales) $app->setLocale($locales[$at]);
            Illuminate\Support\Carbon::setTestNow($now);
            Carbon\CarbonImmutable::setTestNow($now);
            $asked[] = $ask($now);
        }
        return $asked[0] === $asked[1] ? [$asked[0]] : null;
    } finally {
        Model::preventAccessingMissingAttributes($strict);
        Illuminate\Support\Carbon::setTestNow($clock);
        Carbon\CarbonImmutable::setTestNow($clock);
        if ($resolver) Model::setConnectionResolver($resolver);
        foreach ($before as $service => $one) {
            $app->instance($service, $one);
            Facade::clearResolvedInstance($service);
        }
        if ($locale !== null) $app->setLocale($locale);
    }
}
