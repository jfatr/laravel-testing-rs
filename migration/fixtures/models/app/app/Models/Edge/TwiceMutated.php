<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Support\Str;

class TwiceMutated extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    public function setNameAttribute(string $value): void
    {
        $this->attributes['name'] = $value;
        $this->attributes['code'] = Str::slug($value);
    }

    public function setCodeAttribute(string $value): void
    {
        $this->attributes['code'] = 'p-'.$value;
    }
}
