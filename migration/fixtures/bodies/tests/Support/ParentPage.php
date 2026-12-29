<?php
namespace Tests\Support;

class ParentPage
{
    public const PATH = '/first';

    public static function open()
    {
        return visit(static::PATH);
    }
}
