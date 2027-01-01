<?php

$b = new \PhpOffice\PhpSpreadsheet\Spreadsheet;
$b->getActiveSheet()->setCellValue('A1', '')->setCellValue('B1', 'x');
$b->createSheet()->setTitle('Two')->setCellValue('A1', 'two');
$b->setActiveSheetIndex(1);
(new \PhpOffice\PhpSpreadsheet\Writer\Xlsx($b))->save($dir.'/more.xlsx');
$last = (new \PhpOffice\PhpSpreadsheet\Spreadsheet)->getActiveSheet()->setCellValue('XFD1048576', 19.99)->getCell('XFD1048576')->getFormattedValue();
$b->disconnectWorksheets();
$c = \PhpOffice\PhpSpreadsheet\IOFactory::load($dir.'/more.xlsx');
$import = static function (string $csv) use ($dir): array {
    file_put_contents($dir.'/more.csv', $csv);

    return (new \Rap2hpoutre\FastExcel\FastExcel)->withoutHeaders()->import($dir.'/more.csv')->all();
};

return json_encode([
    'active' => [$c->getActiveSheetIndex(), $c->getActiveSheet()->getTitle(), $c->getActiveSheet()->toArray()],
    'empty' => [$c->getSheet(0)->getCell('A1')->getValue(), $c->getSheet(0)->rangeToArray('A1:B1'), $last],
    'gone' => [$b->getSheetCount(), $b->getActiveSheetIndex(), $b->getSheetNames()],
    'csv' => array_map($import, [
        "a,b\n\"Ana\", \"a@b.c\"\n", "a,b\nx, \"y, z\"\n", "a\n\"\"\nx\n\n", "a\nx\n\"\"", "a,b\nx,\"y\r\"\n", "a,b\r\nx,\"y\"\r\n", "a,b\nx,y\r",
        "a\n  \nx\n", "a,b\nx\t,\t\"q\"\n", "a,b\nx,\"\"\n", "a\r\n\r\nx", "a\n\"\"\r\nx", "a,b\nx,y\r\r\n", "a,\nb,", "\n\na\n", "\"a\nb\",c\n", "x, y \n",
    ]),
]);
