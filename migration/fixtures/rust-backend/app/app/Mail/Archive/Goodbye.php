<?php

namespace App\Mail\Archive;

/** The application sends the other one, which has the same short name. */
class Goodbye extends AccountMail
{
    public function build(): self
    {
        return $this->subject('Goodbye')->html('Bye');
    }
}
