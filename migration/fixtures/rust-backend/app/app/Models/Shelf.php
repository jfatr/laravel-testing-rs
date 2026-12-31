<?php

namespace App\Models;

use Franzose\ClosureTable\Models\Entity;

/** A row of a tree, whose place and ancestors a package keeps. */
class Shelf extends Entity
{
    protected $table = 'shelves';

    protected $fillable = ['name'];
}
