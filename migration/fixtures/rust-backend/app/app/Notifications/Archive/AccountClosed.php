<?php

namespace App\Notifications\Archive;

use Illuminate\Notifications\Messages\MailMessage;
use Illuminate\Notifications\Notification;

/** The application sends the other one, which has the same short name. */
class AccountClosed extends Notification
{
    public function via(object $notifiable): array
    {
        return ['mail'];
    }

    public function toMail(object $notifiable): MailMessage
    {
        return (new MailMessage)->subject('Closed')->line('Your account is closed.');
    }
}
