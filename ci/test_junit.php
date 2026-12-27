<?php
declare(strict_types=1);
require __DIR__.'/../migration/junit.php';
$manifest = json_decode(file_get_contents('tests/migrated.rs.json'),true,flags:JSON_THROW_ON_ERROR);
$path = tempnam(sys_get_temp_dir(), 'pest');
try {
    foreach (['it press', 'it click link', 'it press button'] as $label) {
        $xml = '<testsuite>';
        foreach ([$label, 'it click link', 'it issue receipt'] as $name) {
            $xml .= '<testcase file="tests/ParityTest.php" name="'.$name.'"/>';
        }
        file_put_contents($path, $xml.'</testsuite>');
        $accepted = false;
        try {
            $accepted = count(pestResults($manifest,$path,'baseline')) === 3;
        } catch (RuntimeException $error) {
            if ($label === 'it press button') throw $error;
        }
        if ($accepted !== ($label === 'it press button')) throw new RuntimeException("Unexpected match $label");
    }
} finally {
    unlink($path);
}
