<?php

$twice = static function (): string {
    $pdf = new FPDF('P', 'mm', 'A4');
    $pdf->SetCompression(false);
    $pdf->AddPage();
    $pdf->SetFont('Helvetica', '', 12);
    $pdf->Cell(0, 10, 'Page one (of two)');
    $pdf->AddPage('L');
    $pdf->Cell(40, 10, 'Page two', 0, 1);
    $pdf->SetFont('Times', 'B', 9.5);
    $pdf->Ln(5);
    $pdf->Cell(0, 6, '');
    $pdf->Cell(0, 6, 'after');

    return $pdf->Output('S');
};
$long = static function (): string {
    $pdf = new FPDF('L', 'pt', 'letter');
    $pdf->SetCompression(false);
    $pdf->SetFont('Arial', 'BI', 10);
    $pdf->AddPage();
    foreach (range(1, 40) as $line) {
        $pdf->Cell(0, 20, "Line {$line}", 0, 1);
    }

    return $pdf->Output('S');
};
$again = static function (): string {
    $pdf = new FPDF;
    $pdf->SetCompression(false);
    $pdf->AddPage();
    foreach ([['Arial', 12], ['ARIAL', 12], ['Helvetica', 12], ['helvetica', 0], ['Courier', 0], ['Courier', 12]] as [$font, $size]) {
        $pdf->SetFont($font, '', $size);
    }

    return $pdf->Output('S');
};
$pages = static fn (string $pdf): int => (new \setasign\Fpdi\Fpdi)->setSourceFile(\setasign\Fpdi\PdfParser\StreamReader::createByString($pdf));
$why = static function (callable $made): string {
    try {
        return 'nothing: '.$made();
    } catch (\setasign\Fpdi\PdfParser\CrossReference\CrossReferenceException $error) {
        return $error->getCode().' '.$error->getMessage();
    } catch (Exception $error) {
        return $error->getMessage();
    }
};
$blank = new \setasign\Fpdi\Fpdi;
foreach (range(1, 3) as $page) {
    $blank->AddPage();
}
$object = "7 0 obj\n<</Type /XRef /Size 8 /W [1 2 1] /Root 1 0 R /Length 3>>\nstream\nabc\nendstream\nendobj\n";

return json_encode([
    'pages' => [$pages($twice()), $pages($long()), $pages($blank->Output('S')), $pages((new FPDF)->Output('S')), $blank->PageNo()],
    'starts' => str_starts_with($twice(), "%PDF-1.3\n3 0 obj\n"),
    'size' => $why(static fn () => (new FPDF('P', 'mm', 'B9'))->PageNo()),
    'font' => $why(static function () {
        $pdf = new FPDF;
        $pdf->AddPage();
        $pdf->Cell(0, 10, 'x');
    }),
    'closed' => $why(static function () use ($blank) {
        $blank->AddPage();
    }),
    'nothing' => $why(static fn () => $pages("%PDF-1.7\nnot really a pdf")),
    'newer' => $why(static fn () => $pages("%PDF-1.5\n{$object}startxref\n9\n%%EOF")),
    'files' => array_map(static fn (string $pdf) => preg_replace('/CreationDate .*/', 'CreationDate', $pdf), [$twice(), $long(), $again()]),
]);
