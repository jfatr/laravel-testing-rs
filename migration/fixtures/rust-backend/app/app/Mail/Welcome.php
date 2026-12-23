<?php

namespace App\Mail;

class Welcome extends AccountMail
{
    public function build(): self
    {
        return $this->subject('Welcome')->html('Hello');
    }
}
