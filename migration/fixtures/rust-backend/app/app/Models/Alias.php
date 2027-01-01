<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Casts\Attribute;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

/** A user whose columns are changed on their way in. */
class Alias extends Model
{
    use HasFactory;

    protected $table = 'users';

    protected $guarded = [];

    protected $attributes = ['password' => 'none'];

    public function setNameAttribute(?string $typed): void
    {
        if ($typed === null) {
            $this->attributes['name'] = 'nobody';

            return;
        }
        $this->attributes['name'] = self::written($typed);
    }

    public static function written(string $typed): string
    {
        return mb_strtoupper(trim($typed));
    }

    protected function email(): Attribute
    {
        return Attribute::make(
            get: fn (string $kept): string => "<{$kept}>",
            set: fn (string $value): string => strtolower($value),
        );
    }

    protected function secret(): Attribute
    {
        return Attribute::set(fn (string $value, array $attributes): array => [
            'password' => strrev($value),
            'remember_token' => $attributes['name'] ?? $this->password,
        ]);
    }
}
