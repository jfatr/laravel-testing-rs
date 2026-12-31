<?php

namespace Database\Factories;

use Illuminate\Database\Eloquent\Model;

trait ReusesAddress
{
    // In place of Laravel's: the account that has the address already takes what the factory gives.
    public function create($attributes = [], ?Model $parent = null)
    {
        $existing = is_string($attributes['email'] ?? null) && $this->count === null
            ? $this->newModel()->newQuery()->where('email', $attributes['email'])->first()
            : null;
        if ($existing === null) {
            return parent::create($attributes, $parent);
        }
        foreach ($this->getRawAttributes($parent) as $key => $value) {
            $existing->setAttribute((string) $key, $value);
        }
        $existing->forceFill($attributes)->save();
        $this->callAfterCreating(collect([$existing]), $parent);

        return $existing;
    }
}
