<?php

$b = new \PhpOffice\PhpSpreadsheet\Spreadsheet;
$b->getActiveSheet()->setTitle('One')->fromArray([['name', 'n', 'name', ''], [' Añ <&> "q" ', 1.5, true, '00'], [], ['x', 2]]);
$b->createSheet()->setTitle('Two')->setCellValue('C2', 'here');
$b->setActiveSheetIndex(1);
(new \PhpOffice\PhpSpreadsheet\Writer\Xlsx($b))->save($dir.'/one.xlsx');
$b->disconnectWorksheets();
$r = \PhpOffice\PhpSpreadsheet\IOFactory::createReader('Xlsx');
$c = $r->load($dir.'/one.xlsx');
$d = \PhpOffice\PhpSpreadsheet\IOFactory::load($dir.'/one.xlsx');
return json_encode([$r->listWorksheetNames($dir.'/one.xlsx'), $c->getSheet(0)->toArray(), $c->getSheetByName('Two')->toArray(null, true, false, true), $d->getSheet(0)->getCell('A2')->getValue(), $d->getSheet(0)->getHighestRow()], JSON_UNESCAPED_UNICODE);
