<?php

namespace App\Enums;

enum Status: string
{
    case Draft = 'draft';
    case Active = 'active';
    case Done = 'done';
}
