<?php
declare(strict_types=1);

namespace PestRustUnit;

// Processes that fill an empty OPcache at the same time can crash, and the slots of a pool do
// exactly that. On ARM one can find a script in the shared table before the other has written all
// of its entry (php/php-src issue 24319). One can also read where a class is from the shared
// string of its name before that is written (24577). Returns the PHP that fixes both, or null.
function crashFix(string $version): ?string
{
    $fixed = match (true) {
        version_compare($version,'8.5.0-dev','<') => '8.4.29',
        version_compare($version,'8.6.0-dev','<') => '8.5.14',
        default => '8.6.1',
    };
    return version_compare($version,$fixed,'<') ? $fixed : null;
}

// Without shared strings the second one cannot happen. The first has no setting: a short run
// shares no OPcache (compiled.php).
function crashSettings(string $version): array
{
    return crashFix($version) ? ['opcache.interned_strings_buffer'=>'0'] : [];
}

function signalName(int $signal): string
{
    foreach (get_defined_constants(true)['pcntl'] ?? [] as $name=>$value) {
        if ($value===$signal && preg_match('/^SIG[A-Z0-9]+$/D',$name)) return $name;
    }
    return "signal-$signal";
}

// PHP itself crashed: the test that ran is not to blame. A case that Rust gives up ends otherwise.
// $opcache: whether the process had it on.
function crashWarning(int $signal, string $version, bool $opcache): ?string
{
    $name = [SIGSEGV=>'SIGSEGV',SIGBUS=>'SIGBUS',SIGABRT=>'SIGABRT',SIGILL=>'SIGILL'][$signal] ?? null;
    if (!$name) return null;
    $fixed = $opcache ? crashFix($version) : null;
    $known = $fixed ? " PHP before $fixed can crash when several processes fill OPcache at the same time: update PHP." : '';
    return "::warning::A PHP $version process crashed with $name while it ran a test. The failure can be PHP's and not the test's.$known";
}
