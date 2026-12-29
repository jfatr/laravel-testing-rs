<?php
namespace Tests\Concerns;

trait OpensShop
{
    protected function openShop($page)
    {
        return $page->assertSee($this->shopName());
    }

    private function shopName(): string
    {
        return 'Orders';
    }
}
