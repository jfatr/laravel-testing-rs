<?php
namespace App\Fz;

class Jobs
{
    public function __construct(public \Closure $task) {}
    public static function make(): \Closure { return fn () => 1; }
    public static function other(): \Closure { return fn () => 2; }
}
