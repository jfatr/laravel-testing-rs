<?php

it('reads its texts in the language of PHP after a request, though the APP_LOCALE of Rust is another', function () {
    $this->getJson('/api/accounts')->assertOk();

    expect(__('validation.required', ['attribute' => 'name']))->toBe('El campo name es obligatorio.');
});
