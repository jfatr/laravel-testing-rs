<?php

use Illuminate\Http\UploadedFile;
use Illuminate\Support\Facades\File;
use Illuminate\Support\Facades\Storage;
use Tests\Support\Programs;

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

it('has the type that the content of a file says, and else the one of its name', function () {
    Storage::fake('papers');
    $disk = Storage::disk('papers');
    foreach (['a.js', 'a.md', 'a.csv', 'a.xml'] as $name) {
        $disk->put($name, '');
    }
    $disk->put('b.txt', 'hello');
    $disk->put('c.txt', '{"a":1}');
    $disk->put('d.txt', '%PDF-1.4');
    $disk->put('e.bin', UploadedFile::fake()->image('e.png')->getContent());
    UploadedFile::fake()->create('f.pdf', 10)->storeAs('in', 'f.pdf', 'papers');

    expect(array_map(fn (string $name) => $disk->mimeType($name), ['a.js', 'a.md', 'a.csv', 'a.xml', 'b.txt', 'c.txt', 'd.txt', 'e.bin', 'in/f.pdf']))->toBe([
        'application/javascript', 'text/markdown', 'text/csv', 'application/xml', 'text/plain', 'application/json', 'application/pdf', 'image/png', 'application/pdf',
    ]);
});

it('empties a folder and keeps it', function () {
    $folder = sys_get_temp_dir().'/folder-'.uniqid();
    mkdir($folder.'/inner', 0777, true);
    file_put_contents($folder.'/inner/a.txt', 'a');
    file_put_contents($folder.'/b.txt', 'b');

    expect(File::deleteDirectory($folder, true))->toBeTrue()
        ->and(is_dir($folder))->toBeTrue()
        ->and(is_dir($folder.'/inner'))->toBeFalse()
        ->and(file_exists($folder.'/b.txt'))->toBeFalse()
        ->and(File::deleteDirectory($folder))->toBeTrue()
        ->and(is_dir($folder))->toBeFalse()
        ->and(File::deleteDirectory($folder, true))->toBeFalse();
});

it('writes a file a row at a time and reads it again', function () {
    $path = rowsInFile([['Name', 'City'], ['Ann', 'York, New'], ['Bo', '']]);

    expect(rowsOf($path))->toBe([['Name', 'City'], ['Ann', 'York, New'], ['Bo', '']])
        ->and(file_exists($path))->toBeFalse();
});

it('reads XML with SimpleXML', function () {
    $xml = simplexml_load_string('<?xml version="1.0"?><Order code="A1"><Name>Ann</Name><Line n="1"><Price>2.50</Price></Line><Line n="2"><Price>4</Price></Line><Empty/></Order>');
    $prices = [];
    foreach ($xml->Line as $name => $line) {
        $prices[] = [$name, (int) $line['n'], (float) $line->Price];
    }

    expect($xml)->toBeInstanceOf(SimpleXMLElement::class)
        ->and((string) $xml->Name)->toBe('Ann')
        ->and((string) $xml['code'])->toBe('A1')
        ->and($prices)->toBe([['Line', 1, 2.5], ['Line', 2, 4.0]])
        ->and(count($xml->Line))->toBe(2)
        ->and((string) $xml->Line[1]->Price)->toBe('4')
        ->and(isset($xml->Nope))->toBeFalse()
        ->and(isset($xml->Empty))->toBeTrue()
        ->and((string) $xml->xpath('//Line[@n="2"]/Price')[0])->toBe('4');
});

it('reads the lines of a file', function () {
    $file = tempnam(sys_get_temp_dir(), 'lines');
    $lines = function (string $content) use ($file): array {
        file_put_contents($file, $content);

        return array_map(fn (int $flags): array => file($file, $flags), [0, FILE_IGNORE_NEW_LINES, FILE_SKIP_EMPTY_LINES, FILE_IGNORE_NEW_LINES | FILE_SKIP_EMPTY_LINES]);
    };

    expect($lines("a\r\nb\n\n\r\nc"))->toBe([["a\r\n", "b\n", "\n", "\r\n", 'c'], ['a', 'b', '', '', 'c'], ["a\r\n", "b\n", "\n", "\r\n", 'c'], ['a', 'b', 'c']])
        ->and($lines("\n\na\r"))->toBe([["\n", "\n", "a\r"], ['', '', "a\r"], ["\n", "\n", "a\r"], ["a\r"]])
        ->and($lines("a\n"))->toBe([["a\n"], ['a'], ["a\n"], ['a']])
        ->and($lines(''))->toBe([[], [], [], []])
        ->and(file($file))->toBe([]);
    unlink($file);
});

it('writes for who looks at the run', function () {
    expect(Programs::complains("añ\n"))->toBe([4, true]);
});

it('reads the permissions of a file', function () {
    expect(Programs::mode(0640))->toBe('100640')
        ->and(Programs::kind(base_path('tests')))->toBe('4');
});

it('reads what the size of an image tells', function (string $image, $told) {
    $units = PHP_VERSION_ID >= 80500 && $told ? ['width_unit' => 'px', 'height_unit' => 'px'] : [];

    expect(getimagesizefromstring(base64_decode($image)))->toBe($told ? $told + $units : false);
})->with([
    'a PNG' => ['iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', [1, 1, 3, 'width="1" height="1"', 'bits' => 8, 'mime' => 'image/png']],
    'a JPEG' => ['/9j/wAALCAACAAMBAREA', [3, 2, 2, 'width="3" height="2"', 'bits' => 8, 'channels' => 1, 'mime' => 'image/jpeg']],
    'a TIFF of signed shorts' => ['SUkqAAgAAAACAAABCAABAAAABQAAAAEBCAABAAAABwAAAAAAAAA=', [5, 7, 7, 'width="5" height="7"', 'mime' => 'image/tiff']],
    'a TIFF with a side below nothing' => ['SUkqAAgAAAACAAABCAABAAAA//8AAAEBCAABAAAABwAAAAAAAAA=', [4294967295, 7, 7, 'width="-1" height="7"', 'mime' => 'image/tiff']],
    'a TIFF of signed longs' => ['TU0AKgAAAAgAAgEAAAkAAAABAAAABQEBAAkAAAABAAAABwAAAAA=', [5, 7, 8, 'width="5" height="7"', 'mime' => 'image/tiff']],
    'a TIFF with a signed byte' => ['SUkqAAgAAAACAAABBgABAAAABQAAAAEBBAABAAAABwAAAAAAAAA=', [5, 7, 7, 'width="5" height="7"', 'mime' => 'image/tiff']],
    'a TIFF with another type' => ['SUkqAAgAAAACAAABBQABAAAABQAAAAEBBAABAAAABwAAAAAAAAA=', false],
    'a TIFF whose list is cut' => ['SUkqAAgAAAACAAABBAABAAAABQAAAAEBBAABAAAABwAAAA==', false],
]);
