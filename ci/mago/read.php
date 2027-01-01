<?php
declare(strict_types=1);

use PhpParser\NodeTraverser;
use PhpParser\NodeVisitor\NameResolver;
use PhpParser\ParserFactory;

[, $autoload, $list, $mode] = $argv;
require $autoload;
$files = file($list, FILE_IGNORE_NEW_LINES);
if ($mode === 'decode' || $mode === 'decode-json') {
    $decoder = new PhpParser\JsonDecoder;
    // Only read the disposable cache written by this benchmark.
    foreach (array_keys($files) as $index) {
        $bytes = file_get_contents("$argv[4]/$index");
        $nodes = $mode === 'decode' ? unserialize($bytes) : $decoder->decode($bytes);
        if (!is_array($nodes)) throw new RuntimeException("Invalid tree at $index");
        unset($nodes);
    }
    exit;
}
$jobs = $mode === 'read' ? (int)$argv[4] : 1;
$children = [];
for ($lane = 1; $lane < $jobs; ++$lane) {
    $pid = pcntl_fork();
    if ($pid < 0) throw new RuntimeException('fork failed');
    if (!$pid) break;
    $children[] = $pid;
}
if ($lane === $jobs) $lane = 0;
$parser = (new ParserFactory)->createForNewestSupportedVersion();
for ($i = $lane; $i < count($files); $i += $jobs) {
    $nodes = (new NodeTraverser(new NameResolver))->traverse($parser->parse(file_get_contents($files[$i])));
    if ($mode === 'encode' || $mode === 'encode-json') {
        $bytes = $mode === 'encode' ? serialize($nodes) : json_encode($nodes, JSON_THROW_ON_ERROR);
        if (file_put_contents("$argv[4]/$i", $bytes) !== strlen($bytes)) throw new RuntimeException('short write');
    }
    unset($nodes);
}
if ($lane === 0) {
    foreach ($children as $pid) {
        if (pcntl_waitpid($pid, $status) !== $pid || !pcntl_wifexited($status) || pcntl_wexitstatus($status)) {
            throw new RuntimeException('reader failed');
        }
    }
}
