<?php

namespace App\Models;

use App\Observers\ChapterObserver;
use Illuminate\Database\Eloquent\Attributes\ObservedBy;
use Illuminate\Database\Eloquent\Model;

/** A service gives its pages once the row is there. */
#[ObservedBy(ChapterObserver::class)]
class Chapter extends Model
{
    protected $table = 'drafts';

    protected $guarded = [];
}
