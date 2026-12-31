<?php

namespace App\Support;

trait ReadsColumns
{
    public function getAttributeValue($key): mixed
    {
        return parent::getAttributeValue($key);
    }
}
