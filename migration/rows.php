<?php
declare(strict_types=1);

// Each row of a data set is a test with the whole body, so a test of 15 rows had 15 copies of it to compile. The
// rows of one test that only differ in `let name = value;` share one function, which takes those values by row.
function foldRows(string $body): string
{
    $pieces=preg_split('/^(?=pub\(super\) async fn pest_)/m',$body);
    $groups=[];
    foreach ($pieces as $at=>$piece) {
        if (!preg_match('/^pub\(super\) async fn (pest_\w+)_row_(\d+)\(browser: TestApp\) -> Result<\(\)> \{\n(.*)\n\}\s*$/Ds',$piece,$found)) continue;
        // Only the name of the case in this report tells the rows apart.
        $label='("case_%s: {} checks", _checks.get() + ASSERTED.get()%s); }';
        $number=preg_replace('/^pest_(\d+)_.*$/Ds','$1_',$found[1]);
        $lines=explode("\n",str_replace(sprintf($label,$number.($found[2]-1),''),sprintf($label,$number.'{row}',', row = _row - 1'),$found[3]));
        $groups[$found[1].' '.count($lines)][$at]=[(int)$found[2],$lines];
    }
    $isUsed=[];
    foreach ($groups as $key=>$rows) {
        if (count($rows)<2 || ($shared=sharedRows($rows))===null) continue;
        $name=strtok($key,' ').'_rows';
        // Rows of another length, or of another test with the same start, can have the same name.
        $function=isset($isUsed[$name]) ? $name.'_'.count($isUsed) : $name;
        $isUsed[$name]=$isUsed[$function]=true;
        $first=array_key_first($rows);
        foreach ($rows as $at=>[$row]) $pieces[$at]='pub(super) async fn '.strtok($key,' ')."_row_$row(browser: TestApp) -> Result<()> {\n    $function(browser, $row).await\n}\n";
        $pieces[$first]="async fn $function(browser: TestApp, _row: usize) -> Result<()> {\n".implode("\n",$shared)."\n}\n".$pieces[$first];
    }
    return implode('',$pieces);
}

// The lines of the rows with a `match` where they differ, or null when they differ in something else.
function sharedRows(array $rows): ?array
{
    $all=array_column($rows,1);
    $shared=$all[0];
    $texts=null;
    foreach ($shared as $n=>$line) {
        $values=[];
        foreach ($rows as [$row,$lines]) $values[$lines[$n]][]=$row;
        if (count($values)===1) continue;
        $texts ??= array_map(linesInTexts(...),$all);
        if (array_any($texts,static fn($inside)=>isset($inside[$n]))) return null;
        $arms=[];
        $start=null;
        foreach ($values as $written=>$numbers) {
            if (!preg_match('/^(\s*let (?:mut )?\w+(?:: [^=]+)? = )([^&].*);$/D',(string)$written,$found)) return null;
            if ($start!==null && $start!==$found[1]) return null;
            $start=$found[1];
            // Two statements in a line can't be the value of an arm.
            if (str_contains(preg_replace(RUST_TEXT,'""',$found[2]),';')) return null;
            $arms[]=implode(' | ',$numbers).' => '.$found[2].',';
        }
        $shared[$n]=$start.'match _row { '.implode(' ',$arms).' _ => return Err("unknown row of the data set".into()) };';
    }
    return $shared;
}

// A comment has a line of the PHP, which can hold one quote.
const RUST_TEXT='/^\s*\/\/[^\n]*|\br(#*)"(?:.*?)"\1|"(?:[^"\\\\]++|\\\\.)*+"/ms';

// The lines that hold a part of a text of several lines.
function linesInTexts(array $lines): array
{
    $code=implode("\n",$lines);
    preg_match_all(RUST_TEXT,$code,$found,PREG_OFFSET_CAPTURE);
    $inside=[];
    foreach ($found[0] as [$text,$from]) {
        if (!$more=substr_count($text,"\n")) continue;
        $line=substr_count($code,"\n",0,$from);
        for ($i=0;$i<=$more;++$i) $inside[$line+$i]=true;
    }
    return $inside;
}
