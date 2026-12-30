<?php
declare(strict_types=1);

namespace Tests\Support;

use App\Models\Order;
use RuntimeException;

// What a screen asks to Playwright itself: places, pictures and elements that settle.
final class PlacesPage extends ShopPage
{
    protected function path(): string
    {
        return '/orders';
    }

    /** @return array<string, float>|null */
    public function placeOf(string $selector): ?array
    {
        $driver = $this->page->page();
        $place = $driver->unstrict(function () use ($driver, $selector) {
            $element = $driver->locator($selector)->first();
            $element->scrollIntoViewIfNeeded();
            $element->waitForElementState('stable', ['timeout' => 3000]);

            return $element->boundingBox();
        });

        return $place;
    }

    public function placeOfMissing(): ?array
    {
        $driver = $this->page->page();

        return $driver->unstrict(fn () => $driver->locator('#nobody')->boundingBox());
    }

    /** What is in the middle of a place. */
    public function tagAt(array $place): string
    {
        $driver = $this->page->page();

        return $driver->evaluate('(at) => document.elementFromPoint(at.x + at.width / 2, at.y + at.height / 2).tagName', $place);
    }

    public function firstRow(): ?string
    {
        $driver = $this->page->page();
        $rows = self::LIST.' li';

        return $driver->unstrict(fn (): ?string => $driver->locator($rows)->count() > 0 ? $driver->locator($rows)->first()->innerText() : null);
    }

    public function picture(string $selector): string
    {
        $picture = $this->page->page()->locator($selector)->screenshot(['type' => 'jpeg', 'quality' => 60, 'animations' => 'disabled', 'caret' => 'hide', 'scale' => 'css']);

        return base64_decode($picture, true);
    }

    public function rowNumber(string $selector): int
    {
        if (preg_match('/row-(\d+)/', $this->page->page()->locator($selector)->first()->getAttribute('id') ?? '', $found) !== 1) {
            throw new RuntimeException("$selector has no number");
        }

        return (int) $found[1];
    }

    public function writeByKeys(string $text): static
    {
        foreach (mb_str_split($text) as $letter) {
            $this->page->append('value', $letter);
        }

        return $this;
    }

    public function waitUntil(callable $isDone, string $what): mixed
    {
        for ($times = 0; $times < 200; ++$times) {
            $given = $isDone();
            if ($given !== null && $given !== false) {
                return $given;
            }
            $this->page->wait(0.02);
        }
        throw new RuntimeException("never came: $what");
    }

    /** Its closure uses the object that has the method. */
    public function waitForRows(int $before): int
    {
        return (int) $this->waitUntil(
            function () use ($before): ?int {
                $this->open();
                $now = $this->rows();

                return $now !== $before ? $now : null;
            },
            'another row',
        );
    }

    public function rows(): int
    {
        return $this->page->page()->locator(self::LIST.' li')->count();
    }

    public function add(string $name): static
    {
        Order::query()->create(['name' => $name]);

        return $this;
    }

    public function at(string $selector): static
    {
        return $this->waitUntilVisible($selector);
    }

    public function writeAt(string $selector, string $value): static
    {
        $this->at($selector)->page->fill($selector, $value);

        return $this;
    }
}
