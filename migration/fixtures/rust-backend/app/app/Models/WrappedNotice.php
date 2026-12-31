<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;
use Spatie\Translatable\HasTranslations;

/** Its own method reads its columns, and gives what the package does. */
class WrappedNotice extends Model
{
    use HasTranslations {
        HasTranslations::getAttributeValue as translatedValue;
    }

    public $timestamps = false;

    public array $translatable = ['title'];

    protected $table = 'notices';

    protected $fillable = ['title'];

    public function getAttributeValue($key): mixed
    {
        return $this->translatedValue($key);
    }
}
