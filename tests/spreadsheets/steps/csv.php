<?php

file_put_contents($dir.'/a.csv', "\xEF\xBB\xBFid;text;\n1;\"a \"\"b\"\";\nc\";x\r\n\n2;ñ;\n3\n");
$read = (new \Rap2hpoutre\FastExcel\FastExcel)->configureCsv(';', '"', 'UTF-8', true)->import($dir.'/a.csv');
return json_encode([$read->all(), (new \Rap2hpoutre\FastExcel\FastExcel)->configureCsv(';')->startRow(2)->import($dir.'/a.csv')->all()], JSON_UNESCAPED_UNICODE);
