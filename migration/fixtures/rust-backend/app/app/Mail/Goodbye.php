<?php

namespace App\Mail;

use Illuminate\Mail\Mailable;

class Goodbye extends Mailable
{
    public function build(): self
    {
        return $this->subject('Goodbye')->html('Bye');
    }
}
