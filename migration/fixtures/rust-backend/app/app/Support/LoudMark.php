<?php

namespace App\Support;

class LoudMark extends Mark
{
    public const SIGN = '!';

    protected function sign(): string
    {
        return self::SIGN.parent::SIGN;
    }

    public function __toString(): string
    {
        return strtoupper(parent::__toString());
    }
}
