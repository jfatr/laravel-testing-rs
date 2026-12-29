<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class Banged extends Model
{
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    public function setNameAttribute(string $value): void
    {
        $this->attributes['name'] = $value.'!';
    }
}
