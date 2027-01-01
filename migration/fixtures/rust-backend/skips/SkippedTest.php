<?php

it('waits for a service that is not here', function () {
    if (getenv('SERVICE_OF_NOBODY') === false) {
        $this->markTestSkipped('no service here');
    }

    expect(true)->toBeFalse();
});
