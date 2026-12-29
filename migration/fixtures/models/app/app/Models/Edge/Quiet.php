<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class Quiet extends Model
{
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    public function whisper(): void
    {
        OwnSave::query()->where('name', 'target')->first()?->updateQuietly(['size'=>2]);
    }

    public function speak(): void
    {
        OwnSave::query()->where('name', 'target')->first()?->update(['size'=>3]);
    }
}
