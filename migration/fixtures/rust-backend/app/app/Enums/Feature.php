<?php

namespace App\Enums;

enum Feature: string
{
    case Numbers = 'numbers';
    case Labels = 'labels';

    public function text(): string
    {
        return 'has '.$this->value;
    }
}
