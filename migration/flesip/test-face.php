<?php
declare(strict_types=1);

use App\Data\StandardFulfillment\Facturae\{FacturaeDocumentData, FacturaeSigningCredentialsData};
use Tests\Support\Fakes\StandardFulfillment\FakeFaceClient;

// Run against the checkout's test doubles without booting the application.
require $argv[1].'/vendor/autoload.php';
$octaneStream=$reuseSession=true;
require dirname(__DIR__).'/unit/adapter.php';
require __DIR__.'/FaceExchange.php';

if (($argv[2] ?? '')==='request') {
    $app=new Illuminate\Container\Container;
    require __DIR__.'/face-http.php';
    if (!$app->make(App\Services\SecureReference\Contracts\SecretStoreInterface::class)
        instanceof Tests\Support\Fakes\SecureReference\FakeSecretStore) {
        throw new RuntimeException('Missing local certificate store');
    }
    $result=$face->faceSubmitInvoice(new FacturaeSigningCredentialsData('',''),
        'fixture@example.test',new FacturaeDocumentData('<test/>','test.xml'));
    if ($result->resultCode!==$argv[3]) throw new RuntimeException('Unexpected FACe result');
    exit;
}

$dir=sys_get_temp_dir().'/face-test-'.bin2hex(random_bytes(8));
mkdir($dir,0700);
try {
    putenv('LARAVEL_TEST_EFFECTS='.$dir.'/effects.jsonl');
    $exchange=new FaceExchange($dir);
    $fake=new FakeFaceClient;
    foreach (['0','3101'] as $index=>$code) {
        $exchange->afterService($index===0 ? $fake->acceptWithRegistry('FAKE-1') : $fake->rejectWith($code,'Rejected'));
        $process=proc_open([PHP_BINARY,__FILE__,$argv[1],'request',$code],[],$pipes);
        if (proc_close($process)!==0) throw new RuntimeException('FACe request failed');
        $exchange->beforeService();
        $exchange->beforeService();
        if (count($fake->submissions)!==$index+1 || $fake->submissions[$index]['signedInvoiceXml']!=='<test/>') {
            throw new RuntimeException('Missing or duplicated FACe submission');
        }
    }
    echo "Verified accepted and rejected fake FACe requests across PHP processes\n";
} finally {
    foreach (glob($dir.'/*') as $path) unlink($path);
    rmdir($dir);
}
