<?php

return [
    'required' => 'El campo :attribute es obligatorio.',
    'email' => 'El campo :attribute debe ser un correo válido.',
    'string' => 'El campo :attribute debe ser un texto.',
    'integer' => 'El campo :attribute debe ser un entero.',
    'numeric' => 'El campo :attribute debe ser un número.',
    'in' => 'El campo :attribute no es válido.',
    'required_without' => 'El campo :attribute es obligatorio sin :values.',
    'max' => ['numeric' => 'El campo :attribute no pasa de :max.', 'string' => 'El campo :attribute no pasa de :max letras.', 'array' => 'El campo :attribute no pasa de :max elementos.'],
    'min' => ['numeric' => 'El campo :attribute llega a :min.', 'string' => 'El campo :attribute llega a :min letras.', 'array' => 'El campo :attribute llega a :min elementos.'],
    // Of nested fields, and of those that end so.
    'custom' => ['rows.*.name' => ['max' => 'Demasiado largo.'], '*_code' => ['max' => 'Un código corto.']],
    'attributes' => ['rows.*.name' => 'nombre'],
    // Laravel writes the name of the field in capitals.
    'boolean' => 'El campo :ATTRIBUTE debe ser sí o no.',
];
