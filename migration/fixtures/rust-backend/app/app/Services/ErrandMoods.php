<?php

namespace App\Services;

use App\Enums\Mood;

class ErrandMoods
{
    public function told(mixed $mood): string
    {
        if ($mood instanceof Mood) {
            return 'the mood '.$mood->value;
        }

        return is_string($mood) ? "the text $mood" : 'no mood';
    }
}
