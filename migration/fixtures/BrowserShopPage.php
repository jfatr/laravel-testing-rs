<?php
namespace Tests\Pages;

use Pest\Browser\Api\PendingAwaitablePage;

// The helpers that suites keep in a base class: each gives a selector for a name.
trait FindsFields
{
    protected function field(string $label): string {
        return 'internal:label='.json_encode($label).'s';
    }
}

abstract class ShopBasePage
{
    use FindsFields;

    public function __construct(protected PendingAwaitablePage $page) {}

    protected function button(string $name): string {
        return 'internal:role=button[name="'.$name.'"i]';
    }

    protected function exactButton(string $name): string {
        return "internal:role=button[name=\"{$name}\"s]";
    }

    protected static function row(string $name): string {
        return 'li:has(b:text-is("'.$name.'"))';
    }

    public function press(string $name): static {
        $this->page->click($this->button($name));
        return $this;
    }

    public function pressExactly(string $name): static {
        $this->page->click($this->exactButton($name));
        return $this;
    }

    public function offers(string $name): static {
        $this->page->assertVisible($this->button($name));
        return $this;
    }

    public function offersExactly(string $name): static {
        $this->page->assertVisible($this->exactButton($name));
        return $this;
    }

    public function lacks(string $name): static {
        $this->page->assertMissing($this->button($name));
        return $this;
    }
}

final class ShopPage extends ShopBasePage
{
    public function write(string $label, string $value): static {
        $this->page->fill($this->field($label), $value);
        return $this;
    }

    public function lists(string $name): static {
        $this->page->assertVisible(self::row($name));
        return $this;
    }

    public function drops(string $name): static {
        $this->page->click(self::row($name).' >> '.$this->button('Remove'));
        $this->page->assertMissing(self::row($name));
        return $this;
    }

    public function upload(string $path): static {
        $this->page->attach('#photo', $path);
        return $this;
    }

    public function number(int $index): static {
        $this->page->assertVisible('li:visible >> nth='.$index.' >> '.$this->button('remove'));
        return $this;
    }
}
