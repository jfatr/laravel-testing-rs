<?php

namespace App\Models;

use App\Support\ReadsColumns;
use Illuminate\Database\Eloquent\Model;
use Spatie\Translatable\HasTranslations;

/** Another trait reads its columns, so its title gives the texts of every language. */
class PlainNotice extends Model
{
    use HasTranslations, ReadsColumns {
        ReadsColumns::getAttributeValue insteadof HasTranslations;
    }

    public $timestamps = false;

    public array $translatable = ['title'];

    protected $table = 'notices';

    protected $fillable = ['title'];
}
