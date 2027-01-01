<?php

$rows = [['name' => 'Ana', 'n' => 1, 'on' => true, 'none' => null], ['name' => 'ñ <b>', 'n' => 2.5, 'on' => false, 'none' => 'x']];
$path = (new \Rap2hpoutre\FastExcel\FastExcel($rows))->export($dir.'/fast.xlsx');
$texts = (new \Rap2hpoutre\FastExcel\FastExcel(collect([['a' => 'x', 'b' => 'y'], ['a' => null, 'b' => 7], ['a' => '', 'b' => '']])))->export($dir.'/texts.xlsx');
$kept = (new \Rap2hpoutre\FastExcel\FastExcel($rows))->export($dir.'/kept.xlsx', fn ($row) => $row['n'] > 2 ? ['N' => $row['n'], 7 => 'seven'] : null);
$read = fn ($file) => (new \Rap2hpoutre\FastExcel\FastExcel)->import($file)->all();
$book = \PhpOffice\PhpSpreadsheet\IOFactory::createReader('Xlsx')->load($dir.'/fast.xlsx');
$cell = $book->getActiveSheet()->getCell('A2')->getValue();
return json_encode([str_ends_with($path, '/fast.xlsx'), $read($path), $read($texts), $read($kept), (new \Rap2hpoutre\FastExcel\FastExcel)->withoutHeaders()->import($path)->all(), (new \Rap2hpoutre\FastExcel\FastExcel)->import($path, fn ($row) => $row['n'] === 1 ? $row['name'] : null)->all(), (new \Rap2hpoutre\FastExcel\FastExcel)->sheet(2)->import($dir.'/one.xlsx')->all(), (new \Rap2hpoutre\FastExcel\FastExcel)->import($dir.'/one.xlsx')->all(), (string) $cell, $book->getActiveSheet()->toArray(), $book->getSheetNames()], JSON_UNESCAPED_UNICODE);
