<?php

$answers = [];
$ask = static function (string $name, mixed $schema, array $values) use (&$answers): void {
    $validator = new \Opis\JsonSchema\Validator;
    $validator->parser()->setOption('allowDefaults', false);
    foreach ($values as $value) {
        $result = $validator->validate(\Opis\JsonSchema\Helper::toJSON($value), \Opis\JsonSchema\Helper::toJSON($schema));
        $answers[$name][] = $result->isValid() && ! $result->hasError();
    }
};
$ask('types', ['type' => 'integer'], [1, 1.0, 1.5, '1', null, true]);
$ask('two types', ['type' => ['string', 'null']], ['', null, 0, [], ['a' => 1]]);
$ask('number', ['type' => 'number', 'minimum' => 2, 'exclusiveMaximum' => 5], [2, 1.99, 4.5, 5, '3']);
$ask('strict', ['minimum' => 2, 'exclusiveMinimum' => true], [2, 2.5, 'x']);
$ask('parts', ['multipleOf' => 0.5], [1, 1.5, 0.25, 0, 'x']);
$ask('text', ['type' => 'string', 'minLength' => 2, 'maxLength' => 3, 'title' => 'x', 'i18n' => ['es' => 1]], ['ñá', 'ñ', 'abcd', 'abc', 5]);
$ask('pattern', ['pattern' => '^[A-Z]{2}/\d+$'], ['AB/12', "AB/12\n", 'AB12', 12]);
$ask('formats', ['format' => 'date'], ['2026-02-28', '2026-02-30', '26-02-01', 5]);
$ask('time', ['format' => 'date-time'], ['2026-02-28T10:00:00Z', '2026-02-28T10:00:00.5+01:00', '2026-02-28 10:00:00']);
$ask('address', ['format' => 'email'], ['one@example.com', '', 'not-an-address']);
$ask('ip', ['format' => 'ipv4'], ['10.0.0.1', '::1', '10.0.0.256']);
$ask('unknown format', ['format' => 'currency'], ['anything', 12]);
$ask('enum', ['enum' => [1, 'two', null, ['a' => 1], [1, 2]]], [1.0, 'two', null, ['a' => 1.0], [1, 2], [2, 1], ['a' => 2], false]);
$ask('const', ['const' => ['x' => [1]]], [['x' => [1]], ['x' => []], 'x']);
$ask('object', [
    'type' => 'object',
    'required' => ['name'],
    'additionalProperties' => false,
    'properties' => [
        'name' => ['type' => 'string', 'default' => ''],
        'size' => ['type' => 'object', 'properties' => ['wide' => ['type' => 'number']], 'additionalProperties' => ['type' => 'string']],
    ],
], [
    ['name' => 'x'], ['name' => 1], ['size' => 1], ['name' => 'x', 'other' => 1], ['name' => 'x', 'size' => ['wide' => 1, 'z' => 'y']],
    ['name' => 'x', 'size' => ['wide' => 1, 'z' => 2]], ['name' => 'x', 'size' => ['wide' => '1']], [], ['name' => null],
]);
$ask('list', ['type' => 'array', 'items' => ['type' => 'integer'], 'minItems' => 1, 'maxItems' => 3, 'uniqueItems' => true], [[], [1], [1, 2, 3, 4], [1, 1], [1, 1.0], [1, 'x'], ['a' => 1]]);
$ask('groups', ['anyOf' => [['type' => 'string'], ['minimum' => 5]]], ['x', 5, 4]);
$ask('one', ['oneOf' => [['type' => 'integer'], ['minimum' => 5]]], [4, 5, 5.5, 4.5]);
$ask('all', ['allOf' => [['type' => 'integer'], ['minimum' => 5]], 'not' => ['const' => 7]], [4, 5, 7, 5.5]);
$ask('if', [
    'if' => ['properties' => ['kind' => ['const' => 'a']], 'required' => ['kind']],
    'then' => ['required' => ['one']],
    'else' => ['required' => ['two']],
], [['kind' => 'a', 'one' => 1], ['kind' => 'a'], ['kind' => 'b', 'two' => 1], ['kind' => 'b', 'one' => 1], 'x']);
$ask('reference', [
    '$schema' => 'https://json-schema.org/draft/2020-12/schema',
    '$defs' => ['tree' => ['type' => 'object', 'properties' => ['name' => ['type' => 'string'], 'sons' => ['items' => ['$ref' => '#/$defs/tree']]], 'required' => ['name']]],
    '$ref' => '#/$defs/tree',
], [['name' => 'x', 'sons' => [['name' => 'y', 'sons' => []]]], ['name' => 'x', 'sons' => [['name' => 'y', 'sons' => [['nobody' => 1]]]]]]);
$ask('a property that is not allowed', ['properties' => ['no' => false, 'yes' => true]], [['yes' => 1], ['no' => 1]]);
$refused = static function (string $schema, mixed $value): string {
    try {
        return (new \Opis\JsonSchema\Validator)->validate($value, json_decode($schema))->isValid() ? 'valid' : 'invalid';
    } catch (\Throwable) {
        return 'refused';
    }
};
$answers['parts without use'] = array_map($refused, ['{"then":5}', '{"properties":{"b":{"type":7}}}'], [1, (object) []]);

return json_encode($answers);
