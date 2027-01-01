<?php

use Illuminate\Mail\Events\MessageSending;
use Symfony\Component\Mime\Address;
use Symfony\Component\Mime\Email;
use Symfony\Component\Mime\Part\DataPart;

it('keeps what the test writes in an email', function () {
    $email = (new Email)
        ->from('Ana Pérez <ana@example.com>')
        ->to('one@example.com', new Address('two@example.com', 'Two'))
        ->addTo('three@example.com')
        ->subject('Hello')
        ->text('Plain')
        ->html('<p>Rich</p>');

    expect($email->getSubject())->toBe('Hello')
        ->and($email->getTextBody())->toBe('Plain')
        ->and($email->getHtmlBody())->toBe('<p>Rich</p>')
        ->and($email->getFrom()[0]->getName())->toBe('Ana Pérez')
        ->and($email->getFrom()[0]->getAddress())->toBe('ana@example.com')
        ->and(array_map(fn (Address $address) => $address->getAddress(), $email->getTo()))->toBe(['one@example.com', 'two@example.com', 'three@example.com'])
        ->and($email->getCc())->toBe([]);

    $email->to('last@example.com')->cc('copy@example.com')->html(null);

    expect($email->getTo())->toHaveCount(1)
        ->and($email->getCc()[0]->getAddress())->toBe('copy@example.com')
        ->and($email->getHtmlBody())->toBeNull();
});

it('keeps the files of an email', function () {
    $email = (new Email)->attach('one,two', 'rows.csv', 'text/csv')->attach('bytes');
    $email->addPart(new DataPart('more', 'more.txt', 'text/plain'));

    expect($email->getAttachments())->toHaveCount(3)
        ->and($email->getAttachments()[0]->getBody())->toBe('one,two')
        ->and(array_map(fn (DataPart $part) => $part->getFilename(), $email->getAttachments()))->toBe(['rows.csv', null, 'more.txt'])
        ->and(array_map(fn (DataPart $part) => $part->getContentType(), $email->getAttachments()))->toBe(['text/csv', 'application/octet-stream', 'text/plain'])
        ->and((new Email)->getAttachments())->toBe([]);
});

it('gives an email to its event', function () {
    $event = new MessageSending((new Email)->subject('Hello'), ['by' => 'test']);
    $event->message->subject($event->message->getSubject().' again');

    expect($event->message->getSubject())->toBe('Hello again')
        ->and($event->data)->toBe(['by' => 'test']);
});
