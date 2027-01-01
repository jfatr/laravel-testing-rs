<?php
namespace App\Models\Edge;

use Carbon\Carbon;
use Illuminate\Database\Eloquent\Model;

// Dates whose clock is not that of the application, or that it shows twice, or never.
class Clocked extends Model
{
    protected $table = 'clocks';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::creating(function (Clocked $row): void {
            $row->parsed_at = Carbon::parse($row->text)->addHours(1);
            $row->utc_at = now()->utc();
            $row->utc_clock = now()->utc()->format('H:i');
        });
    }
}
