<?php

// The files that a helper of the tests writes a row at a time, as those that a test uploads.
function rowsInMemory(array $rows): string
{
    $handle = fopen('php://temp', 'r+');

    foreach ($rows as $row) {
        fputcsv($handle, $row, ',', '"', '\\');
    }

    rewind($handle);
    $contents = stream_get_contents($handle);
    fclose($handle);

    $path = tempnam(sys_get_temp_dir(), 'rows').'.csv';
    file_put_contents($path, $contents);

    return $path;
}

function rowsInFile(array $rows): string
{
    $path = sys_get_temp_dir().'/rows-'.uniqid().'.csv';
    $handle = fopen($path, 'w');

    if ($handle === false) {
        throw new RuntimeException('The file does not open.');
    }

    foreach ($rows as $row) {
        fputcsv($handle, $row, ',', '"', '\\');
    }

    fclose($handle);

    return $path;
}

function rowsOf(string $path): array
{
    $rows = [];

    if (($handle = fopen($path, 'r')) !== false) {
        while (($row = fgetcsv($handle, 0, ',', escape: '\\')) !== false) {
            $rows[] = $row;
        }
        fclose($handle);
    }

    @unlink($path);

    return $rows;
}

it('writes the rows of a file in memory', function () {
    $path = rowsInMemory([['Name', 'City'], ['Ann "A"', 'New York']]);

    expect(file_get_contents($path))->toBe("Name,City\n\"Ann \"\"A\"\"\",\"New York\"\n");
});

it('writes a file a row at a time and reads it again', function () {
    $path = rowsInFile([['Name', 'City'], ['Ann', 'York, New'], ['Bo', '']]);

    expect(rowsOf($path))->toBe([['Name', 'City'], ['Ann', 'York, New'], ['Bo', '']])
        ->and(file_exists($path))->toBeFalse();
});
