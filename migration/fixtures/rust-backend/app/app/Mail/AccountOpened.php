<?php

namespace App\Mail;

use Illuminate\Mail\Mailable;

/** The notification that the application sends has the same short name, and is told from it. */
class AccountOpened extends Mailable
{
    public function build(): self
    {
        return $this->subject('Opened')->html('Your account is open.');
    }
}
