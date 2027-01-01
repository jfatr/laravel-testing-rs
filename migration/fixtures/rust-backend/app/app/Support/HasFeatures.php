<?php

namespace App\Support;

trait HasFeatures
{
    public function features(): Features
    {
        return Features::for($this->state);
    }
}
