<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class OwnSave extends Model
{
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    public function save(array $options = []): bool
    {
        $this->copy = 'saved';
        return parent::save($options);
    }
}
