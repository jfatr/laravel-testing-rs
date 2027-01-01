<?php

$writer = new \OpenSpout\Writer\XLSX\Writer;
$writer->openToFile($dir.'/spout.xlsx');
$writer->addRow(\OpenSpout\Common\Entity\Row::fromValues([]));
$writer->addRow(\OpenSpout\Common\Entity\Row::fromValues(['name', 'Ñandú & <co>', '007', ' spaced ']));
$first = $writer->getCurrentSheet()->getName();
$writer->addRows([
    \OpenSpout\Common\Entity\Row::fromValues([1, 2.5, true, null, '', 'last']),
    \OpenSpout\Common\Entity\Row::fromValues(['', null]),
    \OpenSpout\Common\Entity\Row::fromValues(['end']),
]);
$second = $writer->addNewSheetAndMakeItCurrent();
$second->setName('More');
$writer->addRow(\OpenSpout\Common\Entity\Row::fromValues(['other', -3]));
$writer->close();

$read = [];
$reader = new \OpenSpout\Reader\XLSX\Reader;
$reader->open($dir.'/spout.xlsx');
foreach ($reader->getSheetIterator() as $sheet) {
    foreach ($sheet->getRowIterator() as $at => $row) {
        $read[$sheet->getName()][$at] = $row->toArray();
    }
}
$reader->close();
$book = \PhpOffice\PhpSpreadsheet\IOFactory::load($dir.'/spout.xlsx');

return json_encode([$first, $read, $book->getSheetNames(), (string) $book->getSheetByName('Sheet1')->getCell('A5')->getValue(), is_string($book->getSheetByName('Sheet1')->getCell('A5')->getValue()), $book->getSheetByName('Sheet1')->getCell('A3')->getValue()]);
