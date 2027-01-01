<?php

$b = new \PhpOffice\PhpSpreadsheet\Spreadsheet;
$s = $b->getActiveSheet();
$names = [$s->getTitle()];
$s->setTitle('Año & más')->setCellValue('A1', '12')->setCellValue('b1', '007')->setCellValue('C1', '1.50')->setCellValue('D1', 'x')->setCellValue('E1', true);
$s->setCellValue('A2', '+5')->setCellValue('B2', '1e3')->setCellValue('C2', '-0.5')->setCellValue('D2', "a\r\nb")->setCellValue('E2', null)->setCellValue('F2', '12345678901234567');
$s->setCellValue([1, 3], '=A1+1')->setCellValueExplicit('B3', '12', 's')->setCellValue('C3', '5.')->setCellValue('D3', '.5')->setCellValue('E3', 'e5')->setCellValue('F3', '1,5');
$names[] = $s->getTitle();
$t = $b->createSheet();
$u = $b->createSheet()->setTitle('last');
$t->fromArray([['name', 'n', 'zero'], ['ñ', 3, 0], ['', 2.5, '0'], [false, true, null]], null, 'B2');
$u->fromArray(['one', 'two']);
$u->fromArray([[0, null, '']], null, 'A3', true);
$cell = $s->getCell('C1');
$one = [$cell->getValue(), $cell->getCoordinate(), $cell->getColumn(), $cell->getRow(), $cell->setValue('9')->getValue(), $s->getCell('Z9')->getValue(), $s->getHighestRow(), $s->getHighestColumn(), $s->getCell('A3')->getValue(), $s->getCell('E1')->getFormattedValue(), $s->getCell('C2')->getFormattedValue()];
return json_encode([$names, $one, $s->toArray(null, false, false), $t->toArray(), $t->toArray('-', true, false, true), $u->toArray(), $u->rangeToArray('A1:B1'), $b->getSheetNames(), $b->getSheetCount(), $b->getSheetByName('LAST')->getTitle(), $b->getSheetByName('no'), $b->sheetNameExists('last'), \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex(703), \PhpOffice\PhpSpreadsheet\Cell\Coordinate::columnIndexFromString('AB')], JSON_UNESCAPED_UNICODE);
