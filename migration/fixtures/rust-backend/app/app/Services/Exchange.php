<?php

namespace App\Services;

use GuzzleHttp\Client;
use GuzzleHttp\Exception\ConnectException;

/** It asks with a client that whoever makes it gives. */
class Exchange
{
    public function __construct(private Client $client) {}

    public function euros(string $day = 'today'): ?int
    {
        try {
            $answer = $this->client->get('https://rates.test/'.$day, ['query' => ['base' => 'usd']]);
        } catch (ConnectException) {
            return null;
        }

        return json_decode((string) $answer->getBody(), true)['eur'];
    }
}
