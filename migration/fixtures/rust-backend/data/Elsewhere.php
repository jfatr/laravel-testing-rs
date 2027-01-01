<?php

namespace Tests;

use App\Models\User;

/** The users of another connection, which sees nothing of the transaction of a case. */
class Elsewhere extends User
{
    protected $connection = 'second';

    protected $table = 'users';
}
