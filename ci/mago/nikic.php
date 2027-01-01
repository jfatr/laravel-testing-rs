<?php
declare(strict_types=1);

use PhpParser\Node;
use PhpParser\NodeVisitor\NameResolver;
use PhpParser\NodeTraverser;
use PhpParser\ParserFactory;

require $argv[1];

function recordNode(Node $node, array &$rows): void
{
    $start = $node->getStartFilePos();
    $end = $node->getEndFilePos() + 1;
    $rows[] = ['node', $start, $end, $node->getType()];
    if ($node instanceof Node\Scalar\String_ || $node instanceof Node\InterpolatedStringPart) {
        $rows[] = ['value', $start, $end, bin2hex($node->value)];
    } elseif ($node instanceof Node\Scalar\Int_ || $node instanceof Node\Scalar\Float_) {
        $rows[] = ['value', $start, $end, is_int($node->value)
            ? (string) $node->value : bin2hex(pack('E', $node->value))];
    }
    if ($node instanceof Node\Name) {
        $name = $node->getAttribute('resolvedName') ?? $node->getAttribute('namespacedName');
        if ($name) $rows[] = ['name', $start, $end, bin2hex((string) $name)];
    } elseif (isset($node->namespacedName, $node->name) && $node->name instanceof Node) {
        $rows[] = ['name', $node->name->getStartFilePos(), $node->name->getEndFilePos()+1,
                   bin2hex((string) $node->namespacedName)];
    }
    foreach ($node->getSubNodeNames() as $key) {
        $children = $node->$key;
        foreach (is_array($children) ? $children : [$children] as $child) {
            if ($child instanceof Node) recordNode($child, $rows);
        }
    }
}

$parser = (new ParserFactory)->createForNewestSupportedVersion();
while (($line = fgets(STDIN)) !== false) {
    $text = file_get_contents(rtrim($line, "\r\n"));
    try {
        $tree = $parser->parse($text);
        $resolver = new NameResolver(null, ['replaceNodes' => false]);
        (new NodeTraverser($resolver))->traverse($tree);
        $rows = [];
        foreach ($parser->getTokens() as $token) {
            if ($token->is([T_COMMENT, T_DOC_COMMENT])) {
                $rows[] = ['comment', $token->pos, $token->pos+strlen($token->text), bin2hex($token->text)];
            }
        }
        foreach ($tree as $node) recordNode($node, $rows);
        echo json_encode(['rows' => $rows], JSON_THROW_ON_ERROR), "\n";
    } catch (PhpParser\Error $error) {
        echo json_encode(['error' => $error->getMessage()], JSON_INVALID_UTF8_SUBSTITUTE), "\n";
    }
}
