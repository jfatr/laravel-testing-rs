<?php
namespace App\Events;

class MemoMade
{
    public function __construct(public \App\Models\Edge\Memo $memo) {}
}
