<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\MorphTo;
use Spatie\Translatable\HasTranslations;

class Letter extends Model
{
    use HasTranslations;

    public $timestamps = false;

    protected $guarded = [];

    /** @var list<string> */
    public array $translatable = ['title'];

    public function about(): MorphTo
    {
        return $this->morphTo();
    }
}
