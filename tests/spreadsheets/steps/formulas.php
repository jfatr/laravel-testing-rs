<?php

return json_encode((new \Rap2hpoutre\FastExcel\FastExcel)->withoutHeaders()->import($book)->map(fn ($row) => array_map(fn ($cell) => is_scalar($cell) || $cell === null ? $cell : $cell->format('Y-m-d H:i:s'), $row))->all(), JSON_UNESCAPED_UNICODE);
