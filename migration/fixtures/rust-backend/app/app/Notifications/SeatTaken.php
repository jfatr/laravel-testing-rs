<?php

namespace App\Notifications;

use App\Mail\SeatFreedMail;
use Illuminate\Notifications\Notification;

class SeatTaken extends Notification
{
    public function via(object $notifiable): array
    {
        return ['mail'];
    }

    public function toMail(object $notifiable): SeatFreedMail
    {
        return (new SeatFreedMail)->to($notifiable->email);
    }
}
