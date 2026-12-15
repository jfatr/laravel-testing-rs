<?php
declare(strict_types=1);

namespace TestingBridge;

use Illuminate\Support\Testing\Fakes\MailFake;

/** Keep only class counts and delivery addresses. Never serialize message bodies. */
final class RecordedMail extends MailFake
{
    public function counts(): array
    {
        $row = [];
        foreach (['sent' => $this->mailables, 'queued' => $this->queuedMailables] as $kind => $messages) {
            $counts = $addresses = [];
            foreach ($messages as $message) {
                $class = $message::class;
                $counts[$class] = ($counts[$class] ?? 0) + 1;
                foreach ($message->to as $recipient) {
                    $address = $recipient['address'];
                    $addresses[$class][$address] = ($addresses[$class][$address] ?? 0) + 1;
                }
            }
            $row[$kind] = (object) $counts;
            $row[$kind.'_to'] = (object) $addresses;
        }
        return $row;
    }
}
