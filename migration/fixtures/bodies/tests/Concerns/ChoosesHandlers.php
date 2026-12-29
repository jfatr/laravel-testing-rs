<?php
declare(strict_types=1);

namespace Tests\Concerns;

// Ways to choose one of the closures of a test, and what a private property says before it has a value.
trait ChoosesHandlers
{
    private int $visited = 0;
    private ?string $later;

    protected function later(object $page): string
    {
        $page->assertSee('Orders');

        return $this->later ?? 'none';
    }

    protected function visits(object $page, mixed $count): int
    {
        try {
            $this->visited = $count;
        } catch (\TypeError) {
            $this->visited = -$this->visited;
        }
        $page->assertSee('Orders');

        return $this->visited;
    }

    // The first table that has the key, which is not the last one that the variable read.
    protected function runsEither(object $page, string $name, array $before, array $after): void
    {
        $handler = $before[$name] ?? null;
        if ($handler === null) {
            $handler = $after[$name] ?? null;
        }
        $handler($page);
    }

    // Rust has a closure of a table by its key, and is_callable() would ask about that.
    protected function runsCallable(object $page, string $name, array $handlers): void
    {
        $handler = $handlers[$name] ?? null;
        if (is_callable($handler)) {
            $handler($page);
        }
    }
}
