<?php

namespace App\Mail;

use Illuminate\Mail\Mailable;

class SeatFreedMail extends Mailable
{
    public function build(): self
    {
        return $this->subject('Seat')->html('Free');
    }
}
