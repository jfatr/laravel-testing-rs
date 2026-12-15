<?php
declare(strict_types=1);

// Pest JUnit identifies each test by its source file and full display label.
function pestResults(array $manifest, string $report, string $root): array
{
    $root = realpath($root);
    if (!$root || !is_file($report)) throw new RuntimeException('Missing Pest report or project');
    $xml = simplexml_load_file($report, SimpleXMLElement::class, LIBXML_NONET);
    if (!$xml) throw new RuntimeException('Invalid Pest report');
    $labels = [];
    foreach ($manifest['cases'] as $entry) {
        if ($entry['status'] !== 'generated') continue;
        $label = $entry['pest_name'];
        if (!is_string($label) || $label === '' || isset($labels[$label])) {
            throw new RuntimeException('Duplicate or empty Pest label');
        }
        $labels[$label] = $entry['rust'];
    }
    $seen = [];
    $hashes = [];
    foreach ($xml->xpath('//testcase') as $case) {
        $label = (string)$case['name'];
        $file = explode('::', (string)$case['file'], 2)[0];
        $path = realpath(str_starts_with($file, '/') ? $file : "$root/$file");
        if (!$path || !is_file($path) || !str_starts_with($path, $root.'/') ||
            ($hashes[$path] ??= hash_file('sha256', $path)) !== $manifest['sha256']) {
            throw new RuntimeException("Unexpected source for $label");
        }
        if (!isset($labels[$label]) || isset($seen[$labels[$label]])) {
            throw new RuntimeException("Unexpected or duplicate Pest test: $label");
        }
        $seen[$labels[$label]] = !isset($case->failure) && !isset($case->error) && !isset($case->skipped);
    }
    if (!$seen || count($seen) !== count($labels)) throw new RuntimeException('Incomplete Pest inventory');
    return $seen;
}

if (realpath($argv[0]) === __FILE__) {
    $manifest = json_decode(file_get_contents($argv[1]), true, flags: JSON_THROW_ON_ERROR);
    $tests = pestResults($manifest, $argv[2], $argv[3]);
    $expected = array_map(fn($id) => $id.'::php', array_keys($tests));
    $actual = array_slice($argv, 4);
    sort($expected);
    sort($actual);
    if ($manifest['review'] !== 0 || $expected !== $actual || in_array(false, $tests, true)) {
        throw new RuntimeException('Pest and Rust test identities or outcomes differ');
    }
}
