<?php
namespace App\Events;

final class HeardMade implements Made
{
    public function __construct(public \App\Models\Edge\Heard $row) {}
}
