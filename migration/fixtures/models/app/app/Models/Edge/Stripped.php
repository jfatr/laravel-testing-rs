<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class Stripped extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    public function setNameAttribute(string $value): void
    {
        $this->attributes['name'] = strip_tags($value);
    }
}
