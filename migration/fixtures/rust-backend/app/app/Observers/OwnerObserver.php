<?php

namespace App\Observers;

use App\Models\Owner;
use App\Services\Greeter;
use App\Services\OwnerNames;
use App\Services\Sealer;

/** It gives a name to `@`, a greeting to `!` and a seal to `*`. */
class OwnerObserver extends CountingObserver
{
    public function __construct(private readonly OwnerNames $names, private readonly Greeter $greeter, private readonly Sealer $sealer) {}

    public function saving(Owner $owner): void
    {
        $owner->name = match ($owner->name[0] ?? '') {
            '@' => $this->names->named($owner->name),
            '!' => $this->greeter->greet($owner->name),
            '*' => $this->sealer->seal($owner->name),
            default => $owner->name,
        };
    }
}
