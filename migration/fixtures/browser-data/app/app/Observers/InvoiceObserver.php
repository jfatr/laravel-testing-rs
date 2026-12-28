<?php

namespace App\Observers;

use App\InvoiceNumbers;
use App\Models\Invoice;

class InvoiceObserver
{
    public function created(Invoice $invoice): void
    {
        $invoice->updateQuietly(['number' => app(InvoiceNumbers::class)->next()]);
    }
}
