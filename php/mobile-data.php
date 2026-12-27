<?php
declare(strict_types=1);

// The data of tests/mobile_data.rs. In a project each method uses its factories and its models: here
// a file beside the effects of the test keeps the articles.
return new class {
    public function createArticle(string $name, float $price, array $tags = ['new']): string
    {
        $articles = $this->articles();
        $id = (string) (count($articles) + 1);
        $articles[$id] = ['name' => $name, 'price' => $price, 'tags' => $tags];
        file_put_contents($this->file(), json_encode($articles, JSON_THROW_ON_ERROR));
        return $id;
    }

    public function findArticles(string $search): array
    {
        $found = [];
        foreach ($this->articles() as $id => $article) {
            if (str_contains($article['name'], $search)) $found[] = ['id' => (string) $id, 'attributes' => $article];
        }
        return $found;
    }

    public function chair(): void
    {
        $this->createArticle('Silla', 12.5);
    }

    public function fails(): never
    {
        throw new DomainException('no factory for it');
    }

    private function articles(): array
    {
        return is_file($this->file()) ? json_decode(file_get_contents($this->file()), true, flags: JSON_THROW_ON_ERROR) : [];
    }

    private function file(): string
    {
        return dirname(getenv('LARAVEL_TEST_EFFECTS')).'/articles.json';
    }
};
