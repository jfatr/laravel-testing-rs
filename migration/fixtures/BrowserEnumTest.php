<?php
use App\Enums\PanelStatus;
use Tests\Pages\BrowserPanel;

it('uses a page enum to choose a translated label', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<button id=item-2>  Emitido </button>"');
    $panel=new BrowserPanel($page);
    $panel->assertStatus(PanelStatus::Issued)->checkIndex(2)->checkLast()->assertTitle('#item-2','Emitido');
    $page->script('document.querySelector("button").onclick=()=>{document.querySelector("button").className="card"}');
    expect($panel->activeCards())->toBe(1);
    $page->script('document.body.innerHTML="<input id=name><b id=usage-2-4>Limit 7</b>"');
    $used=2;
    $max=4;
    $limit=7.8;
    $panel->checkUsage($used,(int)$max,$limit)->enterName(base64_encode('abc'));
    expect($page->inputValue('#name'))->toBe('user-YWJj');
    $row='2-4';
    $panel->selectRow($row)->assertSelectedRow();
    $panel->checkSummary($row,'Limit 7');
    $page->script('document.querySelector("#usage-2-4").insertAdjacentHTML("beforeend","<i hidden>!</i>")');
    expect($page->text('#usage-2-4'))->toBe('Limit 7!');
    $what='panel';
    $observed=$panel->waitForBackend(function (): int {
        static $tries=0;
        $tries++;
        return $tries;
    },'label for '.$what);
    expect($observed)->toBe(1);
});

it('reads decimal amounts and pagination counts', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<b id=amount>-1.234,56 €</b><span id=total>1–10 de 9.876</span>"');
    $panel=new BrowserPanel($page);
    expect($panel->amount('#amount'))->toBe(-1234.56);
    expect($panel->total())->toBe(9876);
});

it('uses shared Pest expectations after a browser read', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<b>record</b>"');
    $removed=$page->script('document.querySelector("b")===null');
    expect(panelRecord($removed))->not->toBeRemoved();
    $page->script('document.querySelector("b").remove()');
    $removed=$page->script('document.querySelector("b")===null');
    expect(panelRecord($removed))->toBeRemoved();
});

it('runs fixture steps only between unsuccessful browser probes', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('window.reads=0; window.checks=0');
    expect($panel->alertText())->toBe('0');
    expect(\Tests\Pages\PendingJobs::steps())->toBe(2);
    $panel->awaitLabel('ready');
    expect(\Tests\Pages\PendingJobs::steps())->toBe(3);
    expect($panel->alertText())->toBe('0');
    expect(\Tests\Pages\PendingJobs::steps())->toBe(3);
    $serviced=new \Tests\Pages\ServicedPanel($page);
    $ready=$serviced->waitForBackend(fn (): bool => \Tests\Pages\PendingJobs::steps()>=5,'two more jobs');
    expect($ready)->toBeTrue();
    expect(\Tests\Pages\PendingJobs::steps())->toBe(5);
});

it('runs page expectations and their diagnostics in order', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('window.listReads=0; document.body.innerHTML=""');
    expect($panel->entries())->toBe([]);
    $page->script('document.body.innerHTML="<ul><li>Perfil</li><li>Configuración</li></ul>"');
    $panel->offers('Configuración')->excludes('Cuenta');
    expect($page->script('window.listReads'))->toBe(4);
});

it('waits for visibility and disappearance by enum case', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('document.body.innerHTML="<b hidden id=marker>A</b>"; setTimeout(()=>document.querySelector("b").hidden=false,180)');
    $panel->awaitStatus(PanelStatus::Issued);
    expect($page->script('document.querySelector("b").hidden'))->toBeFalse();
    $page->script('setTimeout(()=>document.querySelector("b").hidden=true,180)');
    $panel->awaitStatus(PanelStatus::Draft);
    expect($page->script('document.querySelector("b").hidden'))->toBeTrue();
    $page->script('document.body.innerHTML="<input id=details>"');
    $details=$page->script('null');
    $panel->statusDetails(PanelStatus::Draft,$details);
    expect($page->script('document.querySelector("input").value'))->toBe('');
    $details=$page->script('"Approved"');
    $panel->statusDetails(PanelStatus::Issued,$details);
    expect($page->script('document.querySelector("input").value'))->toBe('Approved');
});

it('polls the displayed footer and reads decimal separators', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('window.amountReads=0; window.totals={net:"100.00", tax:"1.234", due:"-1,234.56", extra:"20,00"}; setTimeout(()=>window.totals.total="1.234,56 €",450)');
    $panel->assertFooterAmount('total',1234.56,3.0)->assertFooterAmount('net',100.0)
        ->assertFooterAmount('tax',1234)->assertFooterAmount('due',-1234.56)
        ->assertFooterAmount('extra',20.004);
    $page->script('setTimeout(()=>window.totals.kpi="-1.234,56 €",400)');
    $panel->assertKpi('kpi',-1234.56,3.0)->assertKpi('tax',1234);
    $invoice=new \Tests\Pages\InvoicePanel($page);
    $net=$page->script('10000');
    $invoice->assertFooterAmount('net',$net,1.0);
    expect($page->script('window.amountReads >= 6'))->toBeTrue();
});

it('uses a bound enum label after a single click', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('document.body.innerHTML="<button id=open-status>Show</button><b>Emitido antiguo</b>"; window.opens=0; document.querySelector("button").addEventListener("click",()=>{window.opens++; setTimeout(()=>document.querySelector("b").textContent="Emitido",180)})');
    $panel->waitForStatusLabel(PanelStatus::Issued);
    expect($page->script('window.opens'))->toBe(1);
    expect($page->script('document.querySelector("b").textContent'))->toBe('Emitido');
});

it('binds selectors once for inline and named page reads', function () {
    $page=visit('/');
    $page->script('window.calls=0; document.body.innerHTML="<b hidden>Ready</b>"; setTimeout(()=>document.querySelector("b").hidden=false,250)');
    expect((new BrowserPanel($page))->maybeVisible($page->script('++window.calls; "b"'),2.0))->toBeTrue();
    $panel=new BrowserPanel($page);
    $selector=$page->script('"b"');
    expect($panel->maybeVisible(selector: $selector))->toBeTrue();
    expect($panel->occurrences($selector))->toBe(1);
    expect($panel->visibleNow($page->script('"b"')))->toBeTrue();
    expect($page->script('window.calls'))->toBe(1);
});

it('passes the current tab and a typed panel to helpers', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<button id=change>Before</button>"; document.querySelector("button").onclick=e=>e.target.textContent="After"; true');
    $panel=new BrowserPanel($page);
    expect(buttonText($page))->toBe('Before');
    $observed=showPanel(selector: '#change',view: $panel);
    expect($observed)->toBe(7);
    expect(buttonText($page))->toBe('After');
    expect($panel->occurrences('#change'))->toBe(1);
});

it('repeats a standalone helper probe until its condition holds', function () {
    $screen=visit('/');
    $screen->script('window.attempts=0');
    expect(waitForButton($screen))->toBe('ready');
    expect($screen->script('window.attempts'))->toBe(2);
});

it('loops through selectors and evaluates a guard once for all actions', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<button id=reveal>Show</button><div hidden id=form><input id=name></div>"; document.querySelector("button").onclick=e=>{e.target.hidden=true; document.querySelector("#form").hidden=false}; true');
    $panel=new BrowserPanel($page);
    $name=$page->script('null');
    $panel->showFields(['#reveal'],$name);
    expect($page->script('document.querySelector("#name").value'))->toBe('');
    $name=$page->script('"Ada"');
    $panel->showFields(['#form','#name'],$name);
    expect($page->script('document.querySelector("#name").value'))->toBe('Ada');
});

it('waits for a temporary duplicate to leave before confirming visibility', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<p class=status>Saved</p><p class=status>Saved</p>"; setTimeout(()=>document.querySelector(".status").remove(),500)');
    $page->assertVisible('.status');
    expect($page->script('document.querySelectorAll(".status").length'))->toBe(1);
});

it('waits on shared selectors and parses signed counters', function () {
    $page=visit('/');
    $page->script('setTimeout(()=>document.body.innerHTML="<p id=qty> 42 </p><p id=balance>Saldo -1.234 uds</p>",200)');
    $panel=new BrowserPanel($page);
    $id=$page->script('"qty"');
    expect($panel->visibleNumber($id))->toBe(42);
    expect($panel->signedCount('#balance'))->toBe(-1234);
});

it('preserves a zero string returned by a required script', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<p>Acción</p>"');
    $panel=new BrowserPanel($page);
    $label=$page->script('"Acción"');
    expect($panel->requiredLabel($label))->toBe('0');
});

it('captures a script count before the click and polls the resulting row', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<button id=add>Add</button><p></p>"; document.querySelector("button").onclick=()=>setTimeout(()=>{document.querySelector("p").innerHTML="<b id=line-0 class=item>Added</b>"},150); true');
    $panel=new BrowserPanel($page);
    $panel->addIndexedRow()->waitForItems()->waitForMessage('Added');
    expect($panel->itemCount())->toBe(1);
});

it('compares live input amounts using the validated locale parser', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<input id=price>"; setTimeout(()=>document.querySelector("input").value="1.234,56",200)');
    $panel=new BrowserPanel($page);
    $panel->waitForPrice('1,234.56')->waitForNumericPrice(1234.564);
    expect($page->script('document.querySelector("input").value'))->toBe('1.234,56');
});

it('captures readonly constructor arguments separately for each page instance', function () {
    $page=visit('/');
    $page->script('window.selected=""; window.reads=0; document.body.innerHTML="<button id=bank-a-tab>A</button><button id=bank-b-tab>B</button>"; document.body.addEventListener("click",e=>window.selected+=e.target.textContent)');
    $left=new \Tests\Pages\BranchPanel($page,$page->script('++window.reads; "a"'),'bank');
    $right=new \Tests\Pages\BranchPanel($page,$page->script('++window.reads; "b"'),'bank');
    $left->choose('tab');
    $right->choose('tab');
    $left->choose('tab');
    expect($page->script('window.selected'))->toBe('ABA');
    expect($page->script('window.reads'))->toBe(2);
});

it('closes a picker by tab or by its optional anchor', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<input id=date><button id=outside>Close</button><div id=picker>Pick</div>"; window.closedBy=""; const close=via=>{window.closedBy+=via;setTimeout(()=>document.querySelector("#picker").hidden=true,80)}; document.querySelector("input").addEventListener("blur",()=>close("tab")); document.querySelector("button").addEventListener("click",()=>close("click")); document.querySelector("input").focus()');
    $panel=new BrowserPanel($page);
    $panel->closePicker('#date');
    expect($page->script('document.querySelector("#picker").hidden'))->toBeTrue();
    $page->script('document.querySelector("#picker").hidden=false');
    $panel->closePicker('#date','#outside')->closePicker('#date','#outside');
    expect($page->script('window.closedBy'))->toBe('tabclick');
});

it('projects page reads without coercing flags or dropping nonbreaking spaces elsewhere', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<div id=box><b>1.234&nbsp;567,00</b><b> Next </b></div><button id=reject>Reject</button>"; window.flag=1');
    $panel=new BrowserPanel($page);
    $selector=$page->script('"#reject"');
    $panel->waitForFieldText($selector,'Reject');
    $needle=$page->script('"234"');
    expect($panel->titleContains($needle))->toBeTrue();
    expect($panel->hasAction())->toBeTrue();
    expect($panel->flagIsTrue())->toBeFalse();
    expect($panel->ungroupedTitle())->toBe('1234567,00');
    expect($panel->secondLabel())->toBe('Next');
    $page->script('window.flag=true');
    expect($panel->flagIsTrue())->toBeTrue();
});

it('opens a menu once before each probe and chains actions before a count', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<div id=box></div><button id=first>Open</button><button id=second hidden>Options</button><div id=options hidden><b id=row>Row</b></div>"; window.clicks=0; document.querySelector("#first").onclick=()=>{document.querySelector("#second").hidden=false}; document.querySelector("#second").onclick=()=>{window.clicks++; document.querySelector("#options").hidden=false};true');
    $panel=new BrowserPanel($page);
    expect($panel->menuOffers('row'))->toBeTrue();
    expect($panel->menuOffers('absent'))->toBeFalse();
    $page->script('if(window.clicks !== 2) throw new Error("Unexpected menu click count " + window.clicks)');
    expect($page->script('window.clicks'))->toBe(2);
    foreach (['options','row'] as $id) {
        $panel->activate($id);
    }
    $expected=1;
    expect((new BrowserPanel($page))->addLine()->waitForLines($expected)->lineCount())->toBe(1);
});

it('waits for one of several groups and observes a single removal', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<div id=loading>Loading</div><button id=remove>Remove</button><i class=label>Line</i>"; setTimeout(()=>document.querySelector("#loading").id="group",120); document.querySelector("#remove").onclick=()=>setTimeout(()=>document.querySelector(".label").remove(),90); true');
    $panel=new BrowserPanel($page);
    $panel->awaitGroups()->removeLine();
    expect($panel->lineCount())->toBe(0);
});

it('waits for hydrated inputs before conditionally editing', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<input id=name>";setTimeout(()=>document.querySelector("#name").value="0",200);true');
    $panel=new BrowserPanel($page);
    $panel->awaitInput('#name')->editIfVisible('#missing');
    expect($panel->readField('#name'))->toBe('0');
    $panel->editIfVisible('#name');
    expect($panel->readField('#name'))->toBe('user-updated');
});

it('selects a nullable enum case or its default', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<b id=filter-all>All</b><b id=filter-issued>Issued</b>"');
    $panel=new BrowserPanel($page);
    $panel->assertFilter(PanelStatus::Issued)->assertFilter();
    expect($panel->statusText(PanelStatus::Issued))->toBe('Issued');
});

it('keeps focus and state checks after page actions', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<input id=field><button id=apply>Apply</button>"; document.querySelector("input").onblur=()=>document.querySelector("button").disabled=true;true');
    $panel=new BrowserPanel($page);
    $panel->fillAndBlur('#field')->requireDisabled('#apply');
    expect($page->inputValue('#field'))->toBe('Edited');
});
