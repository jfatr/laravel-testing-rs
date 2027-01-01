<?php

namespace App\Mail;

use Illuminate\Mail\Mailable;

class SeatLeftMail extends Mailable
{
    public function build(): self
    {
        return $this->subject('Seat')->html('Left');
    }
}
