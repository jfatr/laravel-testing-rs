<?php
declare(strict_types=1);
// Random selectors, right and wrong, each on a line after 1 or 0, which is what the translator says of it:
//   php migration/fixtures/selectors.php <how many> [seed]
// src/direct/grammar.rs compares them with what a test says as it runs, and benches/engines/selectors.cjs of
// laravel-browser-rs reads those that begin with 1 on both engines.
require __DIR__.'/../browser-grammar.php';

final class RandomSelectors
{
    private const TEXTS=['"Save"',"'a b'",'"a\"b"','"a>>b"','"x','"a`b"',"'a\nb'",'"\n"','"a"b"','""','"é ñ"','"\u00e9"','"\ud800"','"\0"','"\53 ave"'];
    private const PATTERNS=['/a/i','/a b/','/a"b/','/[a]/','/\w+/','/a>b/','/a>>b/','/a\/b/s','/(a|b)/','/>/','/^sa.e$/i'];
    private const NAMES=['div','li','p','button','*','.a','.b','#i1','#i2','é','a\:b','a\ b','--x','-a','1a','.1','[title]','[data-testid="t1"]','[title=Save i]','[a="b" S]','[a=1]','-->b','\\-','.\\-','\\2d','#\\31 a','.\\0','\\d800','\\110000 b','.a\\.b','[title="\\0"]','[title="\\53 ave"]'];
    private const STATES=[':visible',':scope',':checked',':disabled',':first-child',':FIRST-CHILD',':nth-child(2n + 1)',':nth-child(odd)',':nth-of-type( 2 )',':NTH-CHILD(2N)',
        ':focus-within',':focus',':hover',':lang(es)',':dir(rtl)',':read-only',':open',':last-of-type',':not(:visible)',':empty','::before',':near(b)',':light(b)',':contains("a")',':is()'];
    private const ROLES=['alertdialog','radiogroup','rowheader','gridcell','menuitemcheckbox','button','checkbox','heading','row','foo','option','treeitem','tab','listitem','rowgroup','link','radio','directory'];
    private const ATTRIBUTES=['[checked]','[checked=mixed]','[pressed=true]','[level=2]','[level=0]','[expanded]','[selected=false]','[disabled]','[include-hidden=true]','[description="x"]',
        '[name=/a/i]','[foo]','[name=x]','[name="x" i]','[ checked]','[name="Save"i]','[name="Save"s]'];
    private const LOOSE=['Save','/home','/a/b','/sa/ii','/sa/x','/a\\/b',"it's",'"Save"',"'x'y",'a "b','`x`','  ','','a\\',"a\\'b",'/x/i','a > b',"a'b >> c'd",'"','é ñ','a"b"c','=','>'];

    private static function pick(array $list): string { return $list[mt_rand(0,count($list)-1)]; }

    // What stands after `of`, where the browser takes a list of its own selectors.
    private static function siblings(): string
    {
        $one=static fn()=>self::pick([...self::NAMES,'li:not(.a)','li:is(.a, .b)','p > b','li.a:has(b)','li:has(> b)','li:visible','li:has-text("a")','li:scope','li:nth-child(1 of .b)','p ~ li',':where(.a)','> li']);
        return self::pick([' of ',' OF ','  of  ','of ',' of']).$one().(mt_rand(0,1) ? ', '.$one() : '');
    }

    private static function css(int $depth=0): string
    {
        $css=self::pick(self::NAMES);
        for ($left=mt_rand(0,2);$left>0;$left--) $css.=match($depth>2 ? 9 : mt_rand(0,12)) {
            0=>':has('.self::pick(['','> ','+']).self::css($depth+1).')', 1=>':has-text('.self::pick(self::TEXTS).')', 2=>':text-is( '.self::pick(self::TEXTS).' )',
            3=>':not('.self::css($depth+1).')', 4=>':is('.self::css($depth+1).', '.self::css($depth+1).')', 5=>':text-matches('.self::pick(self::TEXTS).self::pick([', "i"','']).')',
            6=>':nth-match('.self::css($depth+1).', '.mt_rand(0,3).')', 7=>self::pick([':nth-child(',':nth-last-child(']).self::pick(['1','2n','odd','-n + 3','even ']).self::siblings().')',
            8=>self::pick(array_slice(self::NAMES,5)), default=>self::pick(self::STATES),
        };
        return mt_rand(0,3) ? $css : $css.self::pick([' > ',' ','+',' ~ ',', ','  ',"\n",'>',' >> ']).self::css($depth+1);
    }

    private static function part(int $depth): string
    {
        $given=static fn()=>self::pick([...self::TEXTS,...self::PATTERNS]).self::pick(['i','s','']);
        return match(mt_rand(0,13)) {
            0,1,2=>self::css(), 3=>self::pick(['text=','text = ']).self::pick(self::LOOSE),
            4=>self::pick(['role=','internal:role=','role =']).self::pick(self::ROLES).(mt_rand(0,1) ? self::pick(self::ATTRIBUTES) : '').(mt_rand(0,2) ? '' : self::pick(self::ATTRIBUTES)),
            5=>self::pick(['internal:text=','internal:label=']).$given(), 6=>self::pick(['internal:testid=[data-testid=','internal:attr=[title=']).$given().']',
            7=>self::pick(['xpath=','','xpath = ']).self::pick(['//div','(//a)[1]','..','//a[b="c>>d"]',"//a[text()='x'",'','../b','/a']),
            8=>self::pick(['id=','data-testid=','data-test=','foo=','css=','css =','frame=']).self::pick(['x','a b','a"b',' x','','a\b','a>b']),
            9=>self::pick(self::TEXTS), 10=>self::pick(['nth=','nth =']).self::pick(['1','-1','0','x','+1',' 1']), 11=>'visible='.self::pick(['true','false','no']),
            12=>self::pick(['internal:has-text=','internal:has-not-text=']).$given(),
            13=>self::pick(['internal:has=','internal:has-not=','internal:and=','internal:or=','internal:chain=']).json_encode($depth<2 ? self::selector($depth+1) : self::css()),
        };
    }

    public static function selector(int $depth=0): string
    {
        $selector=self::part($depth);
        while (!mt_rand(0,2)) $selector.=self::pick([' >> ','>>','>> ',' >>> ']).self::part($depth);
        if ($depth || mt_rand(0,3)) return $selector;
        // One sign more or less.
        $at=mt_rand(0,max(0,mb_strlen($selector)-1));
        return mb_substr($selector,0,$at).(mt_rand(0,1) ? self::pick(['"',"'",'>','\\',' ',']','(',')','`','=','>>']) : '').mb_substr($selector,$at+mt_rand(0,1));
    }
}

mt_srand((int)($argv[2] ?? 1));
for ($left=(int)$argv[1];$left>0;$left--) {
    $selector=RandomSelectors::selector();
    echo (int)BrowserGrammar::selectors()->reads($selector),json_encode($selector,JSON_THROW_ON_ERROR),"\n";
}
