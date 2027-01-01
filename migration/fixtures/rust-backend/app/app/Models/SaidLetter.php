<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;
use Spatie\Translatable\HasTranslations;

/** A title that is missing reads as a mark. */
class SaidLetter extends Model
{
    use HasTranslations {
        HasTranslations::getAttributeValue as translatedValue;
    }

    public $timestamps = false;

    protected $table = 'letters';

    protected $guarded = [];

    /** @var list<string> */
    public array $translatable = ['title'];

    public function getAttributeValue($key): mixed
    {
        return $this->translatedValue($key) ?: 'untitled';
    }
}
