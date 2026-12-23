<?php

namespace App\Mail;

use Illuminate\Mail\Mailable;

class Welcome extends Mailable
{
    public function build(): self
    {
        return $this->subject('Welcome')->html('Hello');
    }
}
