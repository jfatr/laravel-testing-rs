<?php

namespace App;

use App\Models\Invoice;

class InvoiceNumbers
{
    public function next(): string
    {
        return sprintf('INV-%04d', Invoice::query()->count());
    }
}
