<?php
namespace Tests\Pages;

use App\Enums\PanelStatus;
use RuntimeException;

trait CountsElements
{
    public function occurrences(string $selector): int {
        $driver=$this->driver();
        return (int) $driver->unstrict(fn (): int => $driver->locator($selector)->count());
    }
}

final class SharedSelector
{
    public static function item(int $index): string { return '#item-'.$index; }
}

abstract class AbstractPanel
{
    protected function checkLast(int $count): static {
        $this->page->assertVisible(SharedSelector::item($count - 1));
        return $this;
    }
    protected const PREFIX='#wrong';
    public function checkIndex(int $index): static {
        $this->page->assertVisible(static::PREFIX.sprintf('-%d',$index));
        return $this;
    }

    abstract protected function label(): string;

    public function checkLabel(): static {
        $this->page->assertSee($this->label());
        return $this;
    }
}

class BrowserPanel extends AbstractPanel
{
    use CountsElements;
    public function checkLast(int $count=3): static {
        return parent::checkLast($count);
    }
    protected const PREFIX='#item';
    private const LABEL='Ready';
    private const CONTROL='#check';

    protected function label(): string { return self::LABEL; }

    private static function byId(string $id): string { return '#'.$id; }

    private static function statusLabel(PanelStatus $status): string {
        return match ($status) {
            PanelStatus::Draft=>'Borrador',
            PanelStatus::Issued=>'Emitido',
            default=>throw new \InvalidArgumentException('Unexpected status '.$status->value),
        };
    }

    private static function statusElement(PanelStatus $status): string {
        return $status===PanelStatus::Issued ? 'button' : 'span';
    }

    public function assertStatus(PanelStatus $status): static {
        if ($this->visibleNow(self::statusElement($status).'#item-2')) {
            $this->page->assertVisible('#item-2');
            $this->page->assertVisible('button#item-2');
        }
        $this->page->assertVisible(self::statusElement(PanelStatus::Issued).':text-is("'.self::statusLabel($status).'")');
        return $this;
    }

    private string $activeSelector='';

    public function selectRow(string|int $key): static {
        $this->activeSelector='#usage-'.$key;
        return $this;
    }

    private function missingRowDetail(): string {
        return (string)$this->page->script('document.querySelector("missing").textContent');
    }

    public function checkSummary(string $key,string $value,float $seconds=2.0): static {
        $row='#usage-'.$key;
        $this->ready($row);
        $deadline=microtime(true)+$seconds;
        $seen='';
        while (microtime(true)<$deadline) {
            $seen=trim((string)$this->page->text($row));
            if (str_contains($seen,$value)) return $this;
            $this->page->wait(0.02);
        }
        throw new RuntimeException('Last value '.$seen);
    }

    public function assertSelectedRow(): static {
        $ready=(bool)$this->page->script('document.querySelector("#usage-2-4") !== null');
        if (!$ready) throw new RuntimeException('Missing row '.$this->missingRowDetail());
        $this->page->assertVisible($this->activeSelector);
        return $this;
    }

    public function checkUsage(int $used, int $max, float $limit): static {
        $this->page->assertVisible(sprintf('#usage-%d-%d',$used,$max));
        $this->page->assertSee('Limit '.(int)$limit);
        return $this;
    }

    public function activate(string $id): static {
        $this->page->assertVisible(self::byId($id));
        $this->page->click(self::byId($id));
        return $this;
    }

    public function __construct(protected readonly \Pest\Browser\Api\PendingAwaitablePage $page) {}

    protected function driver(): object { return $this->page->page(); }

    public function assertTitle(string $selector, string $expected): static {
        $this->ready($selector);
        $shown=trim($this->titleOf($selector));
        if ($shown !== $expected) {
            throw new RuntimeException('Unexpected title '.$shown);
        }
        return $this;
    }

    public function titleOf(string $selector): string {
        $driver=$this->driver();
        return (string) $driver->unstrict(fn (): string => $driver->locator($selector)->first()->innerText());
    }

    public function amount(string $selector): float {
        $raw=$this->titleOf($selector);
        $number=preg_replace('/[^\d,.-]/u','',$raw) ?? '';
        $number=str_replace(['.',','],['','.'],$number);
        if ($number==='' || !is_numeric($number)) {
            throw new \RuntimeException('Invalid amount '.$raw);
        }
        return (float)$number;
    }

    public function total(): int {
        $raw=$this->titleOf('#total');
        if (preg_match('/de\s+([\d.]+)/u',$raw,$capture)!==1) {
            throw new \RuntimeException('Invalid total '.$raw);
        }
        return (int)str_replace('.','',$capture[1]);
    }

    public function fillAndBlur(string $selector): static {
        $this->page->fill($selector,'Edited');
        $driver=$this->driver();
        $driver->unstrict(fn () => $driver->locator($selector)->first()->press('Tab'));
        return $this;
    }

    public function requireDisabled(string $button): static {
        $this->ready($button);
        $driver=$this->driver();
        $enabled=(bool)$driver->unstrict(fn (): bool => $driver->locator($button)->first()->isEnabled());
        if ($enabled) throw new RuntimeException('Unexpected enabled button '.$button);
        return $this;
    }

    public function statusText(PanelStatus $status): string {
        $button='#filter-'.$status->value;
        $this->ready($button);
        return trim($this->titleOf($button));
    }

    public function assertFilter(?PanelStatus $status=null): static {
        $key=$status===null ? 'all' : $status->value;
        $this->page->assertVisible('#filter-'.$key);
        return $this;
    }

    public function awaitInput(string $selector, float $seconds=2.0): static {
        $deadline=microtime(true)+$seconds;
        do {
            if ($this->readField($selector) !== '') return $this;
            $this->page->wait(0.02);
        } while (microtime(true)<$deadline);
        throw new RuntimeException('Empty field '.$selector);
    }

    public function editIfVisible(string $selector): static {
        if ($this->maybeVisible($selector,0.12)) {
            $this->ready($selector);
            $this->enterName('updated');
        }
        return $this;
    }

    public function readField(string $selector): string {
        $literal=json_encode($selector, JSON_THROW_ON_ERROR);
        return (string) $this->page->script("document.querySelector({$literal})?.value ?? ''");
    }

    public function enterName(string $name): static {
        $this->page->fill('#name', "user-{$name}");
        return $this;
    }

    private static function tabSelector(string $label): string {
        return 'internal:role=tab[name=/^'.preg_quote($label, '/').'\\s*\\d*$/]';
    }

    public function chooseTab(string $label): static {
        $this->page->click(self::tabSelector($label));
        return $this;
    }

    public function requiredLabel(string $label): string {
        $argument=json_encode($label,JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR);
        $value=$this->page->script("document.querySelector('p').textContent === {$argument} ? '0' : null");
        if ($value===null) throw new RuntimeException(sprintf('Missing %s',$label));
        return (string)$value;
    }

    public function visibleNumber(string $id): int {
        $selector='#'.$id;
        $this->ready($selector);
        $driver=$this->driver();
        $value=(string)$driver->unstrict(fn (): string => $driver->locator($selector)->first()->innerText());
        return (int)trim($value);
    }

    public function signedCount(string $selector): int {
        $this->ready($selector);
        $driver=$this->driver();
        $raw=(string)$driver->unstrict(fn (): string => $driver->locator($selector)->first()->innerText());
        $digits=preg_replace('/[^\d-]/u','',$raw) ?? '';
        if ($digits==='') throw new RuntimeException('Missing digits in '.$raw);
        return (int)$digits;
    }

    public function showFields(array $selectors, ?string $name): static {
        foreach ($selectors as $selector) {
            $this->ready($selector);
        }
        if ($this->visibleNow('#reveal')) {
            $this->page->click('#reveal');
            $this->page->assertVisible('#form');
        }
        if ($name!==null) {
            $this->ready('#name');
            $this->page->fill('#name',$name);
        }
        return $this;
    }

    private function tabAway(string $selector): static {
        $driver=$this->driver();
        $driver->unstrict(fn () => $driver->locator($selector)->first()->press('Tab'));
        return $this;
    }

    public function closePicker(string $input, ?string $anchor=null): static {
        if (!$this->visibleNow('#picker')) return $this;
        if ($anchor===null) {
            $this->tabAway($input);
        } else {
            $this->clickControl($anchor);
        }
        $deadline=microtime(true)+1.0;
        while (microtime(true)<$deadline && $this->visibleNow('#picker')) {
            $this->page->wait(0.02);
        }
        return $this;
    }

    private function openCardTab(): static {
        $this->page->assertEnabled('#item-2');
        $this->clickControl('#item-2');
        return $this->ready('.card');
    }

    private function hasGroup(): bool {
        $labels=['empty','group'];
        foreach ($labels as $label) {
            if ($this->visibleNow(self::byId($label))) return true;
        }
        return false;
    }

    public function awaitGroups(): static {
        $deadline=microtime(true)+2.0;
        while (microtime(true)<$deadline) {
            if (!$this->visibleNow('#loading') && $this->hasGroup()) return $this;
            $this->page->wait(0.02);
        }
        throw new RuntimeException('No groups');
    }

    public function removeLine(): static {
        $before=$this->lineCount();
        $this->clickControl('#remove');
        $deadline=microtime(true)+2.0;
        while (microtime(true)<$deadline) {
            if ($this->lineCount()===$before-1) return $this;
            $this->page->wait(0.02);
        }
        throw new RuntimeException('No line was removed');
    }

    public function menuOffers(string $id): bool {
        $this->clickControl('#first');
        $control='#second';
        $this->page->assertVisible($control);
        $this->page->click($control);
        $this->ready('#options');
        return $this->maybeVisible('#options #'.$id,0.12);
    }

    public function activeCards(): int {
        $this->openCardTab();
        return $this->occurrences('.card');
    }

    public function clickControl(string $selector=self::CONTROL): static {
        $driver=$this->driver();
        $driver->unstrict(fn () => $driver->locator($selector)->first()->click(['force'=>true]));
        return $this;
    }

    public function waitForTextIn(string $selector, string $expected, float $seconds=2.0): static {
        $deadline=microtime(true)+$seconds;
        do {
            if (str_contains($this->titleOf($selector),$expected)) return $this;
            $this->page->wait(0.02);
        } while (microtime(true)<$deadline);
        throw new \RuntimeException(sprintf('Missing %s',$expected));
    }

    public function waitForPath(string $part, float $seconds=2.0): static {
        $deadline=microtime(true)+$seconds;
        do {
            if (str_contains((string)$this->driver()->url(),$part)) return $this;
            $this->page->wait(0.02);
        } while (microtime(true)<$deadline);
        throw new \RuntimeException('Missing '.$part.self::CONTROL.(string)$this->driver()->url());
    }

    public function itemCount(): int {
        return (int)$this->page->script('document.querySelectorAll(".item").length');
    }

    public function addIndexedRow(): static {
        $index=$this->itemCount();
        $this->page->click('#add');
        return $this->ready('#line-'.$index);
    }

    public function waitForItems(): static {
        $deadline=microtime(true)+2.0;
        do {
            if ($this->occurrences('.item')>0) return $this;
            $this->page->wait(0.02);
        } while (microtime(true)<$deadline);
        throw new RuntimeException('Missing items. '.$this->diagnoseItems());
    }

    private function diagnoseItems(): string {
        $errors=['#denied'=>'Denied','#failure'=>'Failed'];
        foreach ($errors as $selector=>$reason) {
            if ($this->visibleNow($selector)) return $reason;
        }
        if ($this->visibleNow('#form')) return 'Empty';
        return 'Loading';
    }

    private function currentMessage(): string {
        return trim((string)$this->page->script('document.querySelector("p").textContent'));
    }

    public function waitForMessage(string $expected): static {
        $deadline=microtime(true)+2.0;
        do {
            if (str_contains($this->currentMessage(),$expected)) return $this;
            $this->page->wait(0.02);
        } while (microtime(true)<$deadline);
        throw new RuntimeException(sprintf('Last value %s',$this->currentMessage()));
    }

    public function lineCount(): int {
        return $this->occurrences('.label');
    }

    public function addLine(): static {
        $before=$this->lineCount();
        $this->page->script('setTimeout(() => document.querySelector("#box").insertAdjacentHTML("beforeend", "<b class=label>Added</b>"), 80)');
        return $this->waitForLines($before+1);
    }

    public function waitForLines(int $expected, float $seconds=2.0): static {
        $deadline=microtime(true)+$seconds;
        do {
            if ($this->lineCount()===$expected) return $this;
            $this->page->wait(0.02);
        } while (microtime(true)<$deadline);
        throw new \RuntimeException(sprintf('Expected %d got %d',$expected,$this->lineCount()));
    }

    public function fillNumber(int $number): static {
        $this->page->fill('#name',(string) $number);
        return $this;
    }

    public function openOption(string $control, ?string $option, int $attempts=2): static {
        $this->ready($control);
        $target=$option ?? '#box';
        for ($i=0;$i<$attempts;$i++) {
            if ($this->visibleNow($target)) {
                if ($option!==null) $this->clickControl($option);
                return $this;
            }
            $this->clickControl($control);
            $deadline=microtime(true)+0.4;
            while (microtime(true)<$deadline) {
                if ($this->visibleNow($target)) {
                    if ($option!==null) $this->clickControl($option);
                    return $this;
                }
                $this->page->wait(0.01);
            }
        }
        throw new \RuntimeException('Menu unavailable');
    }

    public function chooseVisible(string $first, string $other): static {
        $deadline=microtime(true)+0.1;
        while (microtime(true)<$deadline && !$this->visibleNow($first) && !$this->visibleNow($other)) {
            $this->page->wait(0.01);
        }
        if ($this->visibleNow($first)) return $this->ready($first);
        $this->page->assertVisible($other);
        return $this;
    }

    protected function signature(string $selector='b'): string {
        $literal=json_encode($selector,JSON_THROW_ON_ERROR);
        return (string)$this->page->script("document.querySelector({$literal}).textContent");
    }

    protected function waitForChange(string $before, float $seconds=2.0, string $selector='b'): static {
        $deadline=microtime(true)+$seconds;
        while (microtime(true)<$deadline) {
            if ($this->signature($selector)!==$before) return $this;
            $this->page->wait(0.02);
        }
        return $this;
    }

    public function alertText(float $seconds=2.0): string {
        $deadline=microtime(true)+$seconds;
        do {
            $alert=trim((string)$this->page->script('++window.reads < 3 ? "  " : " 0 "'));
            if ($alert!=='') return $alert;
            PendingJobs::advance();
            $this->page->wait(0.02);
        } while (microtime(true)<$deadline);
        $this->page->screenshot(filename:'missing-alert');
        throw new \RuntimeException('Missing alert');
    }

    public function awaitLabel(string $expected, float $seconds=2.0): static {
        $encoded=json_encode($expected,JSON_THROW_ON_ERROR);
        $deadline=microtime(true)+$seconds;
        do {
            if ((bool)$this->page->script("++window.checks > 1 && {$encoded} === 'ready'")) return $this;
            PendingJobs::advance();
            $this->page->wait(0.02);
        } while (microtime(true)<$deadline);
        $this->page->screenshot(filename:'missing-label');
        throw new \RuntimeException('Missing label '.$expected);
    }

    public function dismissWarning(): static {
        $close='#close-warning';
        $this->ready($close);
        $this->page->click($close);
        $deadline=microtime(true)+2.0;
        do {
            $present=(bool)$this->page->script('document.querySelector("#close-warning") !== null');
            if (!$present) return $this;
            $this->page->wait(0.02);
        } while (microtime(true)<$deadline);
        throw new \RuntimeException('Warning still open');
    }

    public function entries(): array {
        return $this->textsOf('li');
    }

    private function textsOf(string $selector): array {
        $json=json_encode($selector,JSON_THROW_ON_ERROR);
        $joined=(string)$this->page->script("(() => {window.listReads++; return Array.from(document.querySelectorAll({$json})).map(n=>n.innerText).join('\\n')})()");
        return $joined==='' ? [] : explode("\n",$joined);
    }

    public function offers(string $label): static {
        expect(in_array($label,$this->entries(),true))->toBeTrue(sprintf(
            'Missing [%s] in [%s]', $label, implode(', ', $this->entries())
        ));
        return $this;
    }

    public function excludes(string $label): static {
        expect(in_array($label,$this->entries(),true))->toBeFalse(sprintf('Unexpected [%s]',$label));
        return $this;
    }

    public function refreshRows(): static {
        $before=$this->signature();
        $this->page->script('setTimeout(()=>document.querySelector("b").textContent="Refreshed",100)');
        return $this->waitForChange($before);
    }

    public function keepRows(): static {
        $unchanged=$this->signature();
        return $this->waitForChange($unchanged,0.06);
    }

    public function assertNoWarning(): static {
        if (!$this->visibleNow('b')) throw new \RuntimeException('Missing row');
        if ($this->visibleNow('#warning')) throw new \RuntimeException('Warning still visible');
        return $this;
    }

    public function awaitDestination(): static {
        $deadline=microtime(true)+2.0;
        while (microtime(true)<$deadline && $this->changingRoute()) {
            $this->page->wait(0.02);
        }
        $this->page->assertPathIsNot('/start');
        return $this;
    }

    private function changingRoute(): bool {
        $route=$this->pathNow();
        return $route==='/start' || str_starts_with($route,'/loading/');
    }

    private function pathNow(): string {
        try {
            $path=(string)$this->page->script('window.location.pathname');
        } catch (\Throwable) {
            return '/start';
        }
        return $path==='' ? '/start' : $path;
    }

    public function waitUntilRemoved(string $selector, float $seconds=2.0): static {
        $deadline=microtime(true)+$seconds;
        while (microtime(true)<$deadline && $this->visibleNow($selector)) {
            $this->page->wait(0.02);
        }
        if ($this->visibleNow($selector)) throw new \RuntimeException('Still visible '.$selector);
        return $this;
    }

    public function visibleNow(string $selector): bool {
        $driver=$this->driver();
        return (bool) $driver->unstrict(fn (): bool => $driver->locator($selector)->first()->isVisible());
    }

    public function maybeVisible(string $selector, float $seconds=0.1): bool {
        $deadline=microtime(true)+$seconds;
        do {
            if ($this->visibleNow($selector)) return true;
            $this->page->wait(0.02);
        } while (microtime(true)<$deadline);
        return false;
    }

    protected function ready(string $selector, float $seconds=2.0): static {
        $until=microtime(true)+$seconds;
        while (microtime(true)<$until && !$this->visibleNow($selector)) {
            $this->page->wait(0.02);
        }
        $this->page->assertVisible($selector);
        return $this;
    }

    public function visibleTitle(string $selector): string {
        $this->ready($selector);
        return $this->titleOf($selector);
    }

    public function enableSwitch(): static {
        $on=(bool) $this->page->script('window.reads++; window.enabled');
        if (!$on) {
            $this->page->click('#switch');
        }
        return $this;
    }

    public function kpiAmount(string $label): float {
        $literal=json_encode($label,JSON_THROW_ON_ERROR);
        $raw=$this->page->script("window.totals[{$literal}] ?? null");
        if ($raw===null || $raw==='') {
            throw new RuntimeException('Missing ['.$label.'].');
        }
        $digitsOnly=preg_replace('/[^\d.,-]/','',(string)$raw) ?? '';
        return (float)str_replace([' ','.',','],['','','.'],$digitsOnly);
    }

    public function assertKpi(string $label,float $expected,float $seconds=25.0): static {
        $deadline=microtime(true)+$seconds;
        $seen=null;
        do {
            try {
                $seen=$this->kpiAmount($label);
                if (abs($seen-$expected)<0.005) return $this;
            } catch (RuntimeException) {}
            $this->page->wait(0.25);
        } while (microtime(true)<$deadline);
        throw new RuntimeException(sprintf('%s was %s, expected %.2f',$label,
            $seen===null ? 'nada' : number_format($seen,2),$expected));
    }

    public function assertFooterAmount(string $description, float $expected, float $seconds=10.0): static {
        $deadline=microtime(true)+$seconds;
        do {
            $current=$this->footerAmount($description);
            if ($current!==null && abs($current-$expected)<0.005) {
                return $this;
            }
            $this->page->wait(0.2);
        } while (microtime(true)<$deadline);
        throw new RuntimeException(sprintf(
            'Missing %s = %.2f after %.0f s, observed %s',
            $description,$expected,$seconds,
            $this->footerAmount($description)===null ? 'nada' : (string)$this->footerAmount($description),
        ));
    }

    private function footerAmount(string $description): ?float {
        $literal=json_encode($description,JSON_THROW_ON_ERROR);
        $raw=$this->page->script("(() => {window.amountReads++; return window.totals[{$literal}] ?? null})()");
        if ($raw===null || $raw==='') {
            return null;
        }
        return self::toAmount((string)$raw);
    }

    private static function sameAmount(string $left, string $right): bool {
        return abs(self::toAmount($left)-self::toAmount($right)) < 0.005;
    }

    private function currentPrice(): string {
        return trim((string)$this->page->script('document.querySelector("#price").value'));
    }

    public function waitForPrice(string $price, float $seconds=3.0): static {
        $this->ready('#price');
        $deadline=microtime(true)+$seconds;
        do {
            $current=$this->currentPrice();
            if ($current!=='' && self::sameAmount($current,$price)) return $this;
            $this->page->wait(0.02);
        } while (microtime(true)<$deadline);
        throw new RuntimeException(sprintf('Expected %s, observed %s',$price,$this->currentPrice()));
    }

    public function waitForNumericPrice(float $expected, float $seconds=3.0): static {
        $deadline=microtime(true)+$seconds;
        $seen='';
        do {
            $seen=$this->currentPrice();
            if ($seen!=='' && abs(self::toAmount($seen)-$expected) < 0.005) return $this;
            $this->page->wait(0.02);
        } while (microtime(true)<$deadline);
        throw new RuntimeException(sprintf('Expected %.2f got %s',$expected,$seen));
    }

    protected static function toAmount(string $formatted): float {
        $digitsOnly=preg_replace('/[^\d.,-]/','',$formatted) ?? '';
        $ultimaComa=strrpos($digitsOnly,',');
        $ultimoPunto=strrpos($digitsOnly,'.');
        if ($ultimaComa!==false && $ultimoPunto!==false) {
            $decimal=$ultimaComa>$ultimoPunto ? ',' : '.';
            $miles=$decimal===',' ? '.' : ',';
            return (float)str_replace([$miles,$decimal],['','.'],$digitsOnly);
        }
        $unico=$ultimaComa!==false ? ',' : ($ultimoPunto!==false ? '.' : null);
        if ($unico===null) {
            return (float)$digitsOnly;
        }
        $posicion=strrpos($digitsOnly,$unico);
        $decimales=strlen($digitsOnly)-$posicion-1;
        return $decimales===2 ? (float)str_replace($unico,'.',$digitsOnly) : (float)str_replace($unico,'',$digitsOnly);
    }

    private const EXCERPT=400;

    private function openStatus(): void {
        $this->page->click('#open-status');
    }

    public function statusUrl(): string {
        return (string)$this->page->script('location.href');
    }

    protected static function statusQuery(string $label): string {
        return 'b:text-is("'.$label.'") >> nth=0';
    }

    public function seesStatusNow(string $label): bool {
        return $this->visibleNow(self::statusQuery($label));
    }

    private function openLabel(string $label,float $seconds=2.0): static {
        $this->openStatus();
        $deadline=microtime(true)+$seconds;
        while (microtime(true)<$deadline) {
            if ($this->seesStatusNow($label)) {
                return $this;
            }
            $this->page->wait(0.02);
        }
        $this->page->screenshot(filename:'missing-status');
        throw new RuntimeException(sprintf('Missing status at %s %s',$this->statusUrl(),
            mb_substr(trim((string)$this->page->script('document.body.innerText')),0,self::EXCERPT)));
    }

    public function waitForStatusLabel(PanelStatus $status): static {
        return $this->openLabel(self::statusLabel($status));
    }

    public function readyDialog(): static {
        return $this->ready('#dialog');
    }

    public function dialogDescription(): string {
        $this->clickControl('#dialog');
        if (!$this->visibleNow('#description')) {
            throw new RuntimeException('Missing description');
        }
        return trim($this->titleOf('#description'));
    }

    public function waitForFieldText(string $selector, string $expected, float $seconds=2.0): static {
        $literal=json_encode($selector,JSON_THROW_ON_ERROR);
        $deadline=microtime(true)+$seconds;
        $seen='';
        do {
            $seen=(string)$this->page->script("document.querySelector({$literal})?.textContent?.trim() ?? ''");
            if ($seen===$expected) return $this;
            $this->page->wait(0.02);
        } while (microtime(true)<$deadline);
        throw new RuntimeException(sprintf('%s was %s',ucfirst($selector),$seen));
    }

    public function hasAction(): bool {
        return $this->visibleNow('#accept') || $this->visibleNow('#reject');
    }

    public function titleContains(string $part): bool {
        return str_contains($this->titleOf('b'),$part);
    }

    public function flagIsTrue(): bool {
        return $this->page->script('window.flag')===true;
    }

    public function ungroupedTitle(): string {
        return str_replace(['.', ' ', "\u{a0}"], '', $this->title());
    }

    public function secondLabel(): string {
        return $this->labels()[1];
    }

    public function headers(): array {
        $driver=$this->driver();
        $headers=$driver->unstrict(fn (): array => $driver->locator('th')->allInnerTexts());
        return array_values(array_filter(array_map(trim(...),$headers),fn (string $h): bool => $h !== ''));
    }

    private function writeDetails(string $value): void {
        $this->page->fill('#details',$value);
    }

    public function statusDetails(PanelStatus $status, ?string $details=null): static {
        if ($status===PanelStatus::Issued) {
            $this->writeDetails($details ?? throw new \InvalidArgumentException('Details required'));
        }
        return $this;
    }

    public function awaitStatus(PanelStatus $status): static {
        $expected=$status===PanelStatus::Issued;
        $deadline=microtime(true)+2.0;
        while (microtime(true)<$deadline && $this->visibleNow('#marker') !== $expected) {
            $this->page->wait(0.02);
        }
        return $this;
    }

    public function labels(): array {
        $selector='#box >> b';
        $this->ready('#box');
        $driver=$this->driver();
        $labels=$driver->unstrict(fn (): array => $driver->locator($selector)->allInnerTexts());
        return array_map(trim(...),$labels);
    }

    public function title(): string {
        return trim($this->titleOf('b'));
    }

    public function settled(float $seconds=2.0): static {
        $labels=['empty','box','unused'];
        $deadline=microtime(true)+$seconds;
        while (microtime(true)<$deadline) {
            if ($this->visibleNow('#initial')) return $this;
            foreach ($labels as $label) {
                if ($this->visibleNow(self::byId($label))) return $this;
            }
            $this->page->wait(0.02);
        }
        throw new \RuntimeException(sprintf('Waiting for %s',$this->label()));
    }

    protected function tryChoose(string $label, bool $exact=false, float $seconds=2.0): bool {
        $literal=json_encode($label, JSON_THROW_ON_ERROR);
        $match=$exact ? 'trim() === wanted' : 'includes(wanted)';
        $deadline=microtime(true)+$seconds;
        do {
            $found=(bool) $this->page->script("(() => {const wanted={$literal};const opt=[...document.querySelectorAll('b')].find(o=>o.textContent.{$match});if(!opt)return false;window.picked=opt.textContent;return true})()");
            if ($found) return true;
            $this->page->wait(0.02);
        } while (microtime(true)<$deadline);
        return false;
    }

    protected function tryOption(string $selector, float $seconds=0.1): bool {
        if (preg_match('/:(text-is|has-text)\\(["\'](.+?)["\']\\)/u', $selector, $matches) === 1) {
            return $this->tryChoose($matches[2], $matches[1] === 'text-is', $seconds);
        }
        throw new \RuntimeException('Expected text');
    }

    private function currentField(): string {
        return trim((string) $this->page->script('document.querySelector("#name").value'));
    }

    public function waitForField(string $value,float $seconds=2.0): static {
        $this->ready('#name');
        $until=microtime(true)+$seconds;
        do {
            if ($this->currentField()===$value) return $this;
            $this->page->wait(0.02);
        } while (microtime(true)<$until);
        throw new \RuntimeException(sprintf('Expected %s, got %s',$value,$this->currentField()));
    }

    public function waitForEither(float $seconds=2.0): static {
        $until=microtime(true)+$seconds;
        while (microtime(true)<$until) {
            if ($this->visibleNow('#missing')) return $this;
            if ($this->visibleNow('#name')) return $this;
            $this->page->wait(0.02);
        }
        throw new \RuntimeException('Expected an input');
    }

    public function dialogText(): string {
        return (string) $this->page->script('window.dialogText');
    }

    public function waitForDialog(string $expected, float $seconds=2.0): static {
        $this->ready('#name');
        $until=microtime(true)+$seconds;
        do {
            $text=$this->dialogText();
            if (str_contains($text,$expected)) return $this;
            $this->page->wait(0.02);
        } while (microtime(true)<$until);
        throw new \RuntimeException(sprintf('Expected %s, got %s',$expected,$this->dialogText()));
    }

    public function waitForTitle(string $expected, float $seconds=2.0): static {
        $until=microtime(true)+$seconds;
        $seen='';
        do {
            $seen=$this->titleOf('b');
            if ($seen===$expected) return $this;
            $this->page->wait(0.02);
        } while (microtime(true)<$until);
        throw new \RuntimeException('Expected '.$expected.', got '.$seen);
    }

    public function dismissMenu(): void {
        if (!$this->visibleNow('#menu')) return;
        $deadline=microtime(true)+1.0;
        while (microtime(true)<$deadline && $this->visibleNow('#menu')) {
            $this->page->script('(() => { if (++window.closes === 2) document.querySelector("#menu").remove(); })()');
            $this->page->wait(0.02);
        }
        if ($this->visibleNow('#menu')) {
            $this->page->screenshot(filename:'stuck-menu');
            throw new \RuntimeException('Menu is still open');
        }
    }

    public function closeIfOpen(): static {
        if (!$this->visibleNow('#menu')) return $this;
        $this->dismissMenu();
        return $this;
    }

    public function whenReady(): static {
        if ($this->visibleNow('#name')) $this->checkLabel();
        if (!$this->maybeVisible('#name',0.1)) throw new \RuntimeException('Missing input');
        return $this;
    }

    public function clearChips(float $seconds=1.0): void {
        $deadline=microtime(true)+$seconds;
        do {
            $remaining=(int) $this->page->script('--window.chips');
            if ($remaining===0) return;
            $this->page->wait(0.02);
        } while (microtime(true)<$deadline);
    }

    public function pickLabel(string $label): static {
        return $this->tryMenu('#check','b:text-is("'.$label.'")');
    }

    public function chooseInPortal(string $control, string $label): static {
        $this->ready($control);
        for ($i=1;$i<=3;$i++) {
            $this->page->click($control);
            if ($this->tryChoose($label,exact:true,seconds:0.1)) {
                return $this;
            }
            $this->page->script('window.closedMenus++');
            $this->page->wait(0.02);
        }
        throw new \RuntimeException('Missing exact option '.$label);
    }

    public function tryMenu(string $control,string $option,int $attempts=2): static {
        $this->ready($control);
        for ($i=1;$i<=$attempts;$i++) {
            $this->page->click($control);
            if ($this->maybeVisible($option,0.12) && $this->tryOption($option)) {
                return $this;
            }
            $this->page->script('window.closedMenus++');
            $this->page->wait(0.02);
        }
        throw new \RuntimeException('Option '.$option.' did not appear');
    }

    public function choose(string $label): static {
        if ($this->tryChoose($label,true)) return $this;
        $actual=(string) $this->page->script('document.querySelector("b").textContent');
        throw new \RuntimeException(sprintf('Missing %s, saw %s',$label,$actual));
    }

    public function awaitChoice(string $expected, float $seconds=2.0): static {
        $literal=json_encode($expected,JSON_THROW_ON_ERROR);
        $deadline=microtime(true)+$seconds;
        while (microtime(true)<$deadline) {
            $ok=(bool) $this->page->script("window.picked === {$literal}");
            if ($ok) return $this;
            $this->page->wait(0.02);
        }
        throw new \RuntimeException('Expected '.$expected);
    }

    public function waitForBackend(callable $probe,string $what,float $seconds=2.0): mixed {
        $deadline=microtime(true)+$seconds;
        do {
            $value=$probe();
            if ($value!==null && $value!==false) return $value;
            $this->page->wait(0.02);
        } while (microtime(true)<$deadline);
        throw new \RuntimeException(sprintf('Missing %s',$what));
    }
}

final class ServicedPanel extends BrowserPanel
{
    public function waitForBackend(callable $check,string $description,float $budget=1.5): mixed {
        return parent::waitForBackend(function () use ($check) {
            PendingJobs::advance();
            return $check();
        },$description,$budget);
    }
}

final class InvoicePanel extends BrowserPanel
{
    public function assertFooterAmount(string $description, float $expected, float $seconds=10.0): static {
        $deadline=microtime(true)+$seconds;
        do {
            $current=$this->footerAmount($description);
            if ($current!==null && abs($current-$expected)<0.005) {
                return $this;
            }
            $this->page->wait(0.2);
        } while (microtime(true)<$deadline);
        throw new RuntimeException(sprintf(
            'Missing %s = %.2f after %.0f s, observed %s',
            $description,$expected,$seconds,
            $this->footerAmount($description)===null ? 'nada' : (string)$this->footerAmount($description),
        ));
    }

    private function footerAmount(string $description): ?float {
        $literal=json_encode($description,JSON_THROW_ON_ERROR);
        $raw=$this->page->script("(() => {window.amountReads++; return window.totals[{$literal}] ?? null})()");
        if ($raw===null || $raw==='') {
            return null;
        }
        $digitsOnly=preg_replace('/[^\d.,-]/','',(string)$raw) ?? '';
        return (float)str_replace([' ','.',','],['','','.'],$digitsOnly);
    }
}

final class BranchPanel extends BrowserPanel
{
    public function __construct(
        \Pest\Browser\Api\PendingAwaitablePage $page,
        private readonly string $branch,
        private readonly string $group,
    ) {
        parent::__construct($page);
    }

    private function section(string $id): string {
        return '#'.$this->group.'-'.$this->branch.'-'.$id;
    }

    public function choose(string $id): static {
        $this->page->click($this->section($id));
        return $this;
    }
}
