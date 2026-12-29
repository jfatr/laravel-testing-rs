<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class Hit extends Model
{
    public $timestamps = false;
    protected $guarded = [];
    public function save(array $options = []): bool
    {
        $this->hits = 7;
        return parent::save($options);
    }
}
