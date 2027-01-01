<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\MorphTo;
use Spatie\Translatable\HasTranslations;

/** Its title has a text for each language, and reads as the one of the application. */
class Notice extends Model
{
    use HasTranslations;

    public $timestamps = false;

    public array $translatable = ['title'];

    protected $fillable = ['title'];

    public function about(): MorphTo
    {
        return $this->morphTo();
    }
}
