<?php
use App\Enums\PanelStatus;
use Tests\Pages\BrowserPanel;

it('uses a page enum to choose a translated label', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<button id=item-2>  Emitido </button>"');
    $panel=new BrowserPanel($page);
    expect($panel->statusHeading(PanelStatus::Issued))->toBe('Emitido');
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

it('types through dynamically bound form selectors', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<input id=one><input name=two><input data-testid=three>";window.calls=0');
    $panel=new BrowserPanel($page);
    $panel->typeField($page->script('++window.calls; "#one"'),'one')
          ->typeField($page->script('"two"'),'two')
          ->typeField($page->script('"@three"'),'three');
    expect($page->script('Array.from(document.querySelectorAll("input"),el=>el.value).join(",")'))->toBe('one,two,three');
    expect($page->script('window.calls'))->toBe(1);
});

it('dispatches only the selected branch on an existing page', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<input id=one>"');
    $panel=new BrowserPanel($page);
    $active=$page->script('true');
    if ($active) {
        $panel->typeField('#one','a')->typeField('#one','b');
    } else {
        $panel->typeField('#one','x');
    }
    if (!$active) $page->fill('#one','wrong');
    expect($page->inputValue('#one'))->toBe('ab');
});

it('waits for the expected toast before reading its text', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<div id=failure hidden>Waiting</div>"; setTimeout(()=>{const el=document.querySelector("#failure"); el.textContent="Rejected"; el.hidden=false},150);true');
    $panel=new BrowserPanel($page);
    expect($panel->errorText())->toBe('Rejected');
});

it('retains the visible result before closing a temporary menu', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<button id=toggle>Open</button><div hidden id=details>Details</div>"; document.querySelector("button").onclick=()=>document.querySelector("#details").hidden=false;true');
    $panel=new BrowserPanel($page);
    expect($panel->hidesExpected())->toBeTrue();
    expect($panel->openAndRead())->toBeTrue();
    expect($page->script('document.querySelector("#details").hidden'))->toBeTrue();
});

it('reads named counts and the last meaningful line in each cell', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<table><tr id=stats><td>AB<br> A B <br></td><td> 7 </td><td> 12 </td></tr><tr><td>Zero<br>0</td></tr><tr><td> </td></tr></table>"');
    $panel=new BrowserPanel($page);
    expect($panel->labelCounts('#stats'))->toBe(['pending'=>7,'issued'=>12]);
    expect($panel->lastLines())->toBe(['A B','0','']);
});

it('opens a menu only when the direct action is unavailable', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('document.body.innerHTML="<button id=direct>Direct</button><button id=toggle>Menu</button><div hidden id=item>Item</div>";window.opens=0;document.querySelector("#toggle").onclick=()=>{window.opens++;document.querySelector("#item").hidden=false};true');
    expect($panel->offersItem())->toBeTrue();
    expect($page->script('window.opens'))->toBe(0);
    $page->script('document.querySelector("#direct").hidden=true');
    expect($panel->offersItem())->toBeTrue();
    expect($page->script('window.opens'))->toBe(1);
    $page->script('document.querySelector("#toggle").hidden=true');
    expect($panel->offersItem())->toBeFalse();
    expect($page->script('window.opens'))->toBe(1);
});

it('uses a visit as the first page constructor argument', function () {
    $panel=new BrowserPanel(visit('/'));
    expect($panel->currentPath())->toBe('/');
});

it('honours a runtime skip after a browser observation', function () {
    $panel=new BrowserPanel(visit('/'));
    expect($panel->currentPath())->toBe('/');
    if (\Tests\Pages\PendingJobs::paused()) {
        $this->markTestSkipped('Fixture requested a pause');
    }
    expect(\Tests\Pages\PendingJobs::paused())->toBeFalse();
});

it('visits a path with one complete runtime segment', function () {
    $section='about';
    $panel=new BrowserPanel(visit("/{$section}"));
    expect($panel->currentPath())->toBe('/about');
});

it('reads each named form field once in source order', function () {
    $page=visit('/');
    $page->script('window.order=[];document.body.innerHTML="<input id=first value=0><input id=second value=B>"');
    $panel=new BrowserPanel($page);
    expect($panel->formValues())->toBe(['first'=>'0','second'=>'B']);
    expect($page->script('window.order'))->toBe(['#first','#second']);
});

const PANEL_TEST_AMOUNT = 120.5;

it('binds arithmetic constants and ternaries at the action', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('window.amountReads=0;window.totals={net:"120,50"};document.body.innerHTML="<b id=item-6>Six</b>"');
    $yes=$page->script('true');
    $panel->checkIndex(2 * 3)
        ->assertFooterAmount('net',PANEL_TEST_AMOUNT,1.0)
        ->assertKpi('net',$yes ? 120.5 : 10.0,1.0);
    expect($page->script('window.amountReads > 0'))->toBeTrue();
});

it('specializes a nullable dataset action for each row', function (?string $description,string $expected) {
    $page=visit('/');
    $page->script('document.body.innerHTML="<input id=field>"');
    $panel=new BrowserPanel($page);
    if ($description !== null) {
        $panel->typeField('#field',$description);
    }
    expect($page->inputValue('#field'))->toBe($expected);
})->with(['none'=>[null,''],'filled'=>['abc','abc']]);

it('finishes async page actions before cleaning up the same page', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<input id=field>"');
    $panel=new BrowserPanel($page);
    try {
        $panel->typeField('#field','first');
    } finally {
        $page->script('window.saved=document.querySelector("#field").value');
        $panel->typeField('#field','-last');
    }
    expect($page->script('window.saved'))->toBe('first');
    expect($page->inputValue('#field'))->toBe('first-last');
});

it('retries a closed menu and keeps an open menu visible', function () {
    $page=visit('/');
    $page->script('window.opens=0;document.body.innerHTML="<button id=trigger>Show</button><div id=choices hidden>Choices</div><span>One selected</span>"; document.querySelector("button").onclick=()=>{document.querySelector("#choices").hidden=++window.opens!==2};true');
    $panel=new BrowserPanel($page);
    $panel->waitForSelection(1)->openDropdown('#trigger')->openDropdown('#trigger');
    expect($page->script('window.opens'))->toBe(2);
    $page->script('document.querySelector("span").textContent="3 selected"');
    $panel->waitForSelection(3);
    expect($page->script('document.querySelector("#choices").hidden'))->toBeFalse();
});

it('switches page objects on one tab and excludes intermediate paths', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<button id=edit>Edit</button><button id=save hidden>Save</button><div id=done hidden>Ready</div>"; document.querySelector("#edit").onclick=()=>{history.replaceState(null,"","/list/edit");document.querySelector("#save").hidden=false}; document.querySelector("#save").onclick=()=>{history.replaceState(null,"","/list/review");setTimeout(()=>history.replaceState(null,"","/list"),180);setTimeout(()=>document.querySelector("#done").hidden=false,320)};true');
    $list=new BrowserPanel($page);
    $editor=$list->openEditor();
    $returned=$editor->finishEdit();
    expect($returned->currentPath())->toBe('/list');
    expect($list->currentPath())->toBe('/list');
    expect($page->script('document.querySelector("#done").hidden'))->toBeFalse();
    $list->openEditor()->finishEdit()->backOnList();
    expect($page->script('location.pathname'))->toBe('/list');
});

it('captures one complete state and waits for a numeric label', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('window.samples=0;window.stepLabel="waiting";document.body.innerHTML="<b hidden id=optional>  Bravo  </b>"');
    $snapshot=$panel->processingState();
    expect($snapshot['sequence'])->toBe(3);
    expect($snapshot['ready'])->toBeTrue();
    expect($panel->sampleText('0'))->toBe('0');
    $page->script('window.samples=0;true');
    $panel->sampleContains('Panel Ready','Ready',1.0);
    expect($page->script('window.samples'))->toBe(5);
    $page->script('setTimeout(()=>document.body.insertAdjacentHTML("beforeend","<span id=loaded data-label=ready>Ready</span><div id=menu><button disabled>Open</button></div>"),120);true');
    expect($panel->disabledItem())->toBeTrue();
    expect($panel->loadedSource())->toBe('ready');
    $page->script('document.body.insertAdjacentHTML("beforeend","<p id=summary>Loading</p>");setTimeout(()=>document.querySelector("#summary").innerText="Selected 0 of 23",120);true');
    expect($panel->summaryCount())->toBe(0);
    $page->script('setTimeout(()=>document.querySelector("#summary").innerText="Selected 12 of 23",120);true');
    $panel->expectSummary(12);
    expect($panel->optionalTitle())->toBe('');
    expect($panel->currentStep())->toBe(0);
    $page->script('document.querySelector("b").hidden=false;setTimeout(()=>window.stepLabel="Page 1-2",120);true');
    $panel->awaitStep(12);
    expect($panel->currentStep())->toBe(12);
    expect($panel->optionalTitle())->toBe('Bravo');
});

it('advances a fixture only while a new editor is pending', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('document.body.innerHTML="<button id=save>Save</button><input id=name>";setTimeout(()=>history.replaceState(null,"","/editing"),450);true');
    $editor=$panel->waitEditor();
    $editor->typeDefault();
    $ticks=\Tests\Pages\PendingJobs::steps();
    expect($ticks)->toBeGreaterThan(0);
    expect($panel->waitEditor()->nameValue())->toBe('Alpha');
    expect(\Tests\Pages\PendingJobs::steps())->toBe($ticks);
});

it('stops clicking a visible menu and waits while the old row count remains', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('window.presses=0;document.body.innerHTML="<span id=draft-pane>Draft</span><input id=note value=start><button id=open>Open</button><button id=drop>Drop</button><div id=popup hidden>Menu</div><b class=item>One</b>"; document.querySelector("#open").onclick=()=>document.querySelector("#popup").hidden=++window.presses!==2;document.querySelector("#drop").onclick=()=>setTimeout(()=>document.querySelector(".item").remove(),140);true');
    $panel->selectPane(PanelStatus::Draft)->fillNote();
    $note=$page->script('null');
    $panel->fillNote($note);
    expect($page->inputValue('#note'))->toBe('start');
    $page->script('document.querySelector("span").id="sent-pane"');
    $panel->selectPane(PanelStatus::Issued)->fillNote('changed')->tryPanel('#open')->dropRow();
    expect($panel->itemCount())->toBe(0);
    expect($page->script('window.presses'))->toBe(2);
    expect($page->inputValue('#note'))->toBe('changed');
    $page->script('setTimeout(()=>document.querySelector("#popup").hidden=true,120);true');
    $panel->awaitClosed();
    expect($page->script('document.querySelector("#popup").hidden'))->toBeTrue();
});

it('binds a model route key once and checks a negated enum selector', function () {
    $record=panelRecord(false);
    $page=visit('/');
    $page->script('document.body.innerHTML="<b id=row-1>Emitido</b>"');
    $panel=new BrowserPanel($page);
    $panel->expectRecord($record,PanelStatus::Issued);
    expect($record->getRouteKey())->toBe(2);
});

it('takes one viewport measurement and preserves missing elements', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('document.body.innerHTML="<span id=loaded>Ready</span>"');
    $measure=$panel->viewportData(600,820);
    expect($measure['window']['width'])->toBe(600);
    expect($measure['window']['height'])->toBe(820);
    expect($panel->boxData('#missing'))->toBeNull();
    $box=$panel->boxData('#loaded');
    expect($box['width'])->toBe(1.75);
});

it('uses the final URL when a redirect stays pending', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('document.body.innerHTML="<button id=redirect>Go</button>";window.presses=0;document.querySelector("#redirect").onclick=()=>{window.presses++;history.replaceState(null,"","/pending");if(window.presses===1)setTimeout(()=>history.replaceState(null,"","/done"),150)};true');
    expect($panel->landing())->toContain('/done');
    expect($panel->landing(0.06))->toContain('/pending');
    expect($page->script('window.presses'))->toBe(2);
});

it('waits for the visible amount and normalizes both nonbreaking spaces', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('document.body.innerHTML="<p hidden id=description>Loading</p>";setTimeout(()=>{const p=document.querySelector("#description"); p.hidden=false; p.innerHTML="Due 1&#8239;234&nbsp;EUR"},150);true');
    $expected='1 234 EUR';
    expect($panel->descriptionNaming($expected))->toBe('Due 1 234 EUR');
});

it('records the matching PDF after a chained action without losing binary bytes', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('document.body.innerHTML="<button id=arm>Arm</button><button id=record>PDF</button>";document.querySelector("#arm").onclick=()=>document.querySelector("#record").onclick=()=>{URL.createObjectURL(new Blob(["other"],{type:"text/plain"}));setTimeout(()=>URL.createObjectURL(new Blob(["%PDF-",new Uint8Array([0,255,1])],{type:"application/pdf"})),120)};true');
    $file=$panel->clickControl('#arm')->recordedPdf();
    expect(base64_encode($file))->toBe('JVBERi0A/wE=');
});

it('matches a preview against its stored bytes and media digest', function () {
    $record=panelRecord(false);
    $page=visit('/');
    $page->script('document.body.innerHTML="<span id=preview>%PDF-sample</span>"');
    $panel=new BrowserPanel($page);
    $panel->verifyPreview($record);
});

it('uses the first matching column and waits for a new nonempty preview', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('document.body.innerHTML="<table><tr><th id=name>Name</th><th id=date>Date</th></tr><tr><td>A</td><td>B</td></tr></table>";window.previewKeys=[7,0,7,9,0,11];true');
    $panel->requireHeaders('name','date');
    expect($panel->columnText('name'))->toBe('A');
    expect($panel->columnText('date'))->toBe('B');
    $before=$panel->previewKey();
    $updated=$panel->awaitPreview($before);
    expect($updated)->toBe(9);
    $panel->awaitPreview($updated);
    expect($page->script('window.previewKeys.length'))->toBe(0);
});

it('waits for strict script text and a row to lose its old label', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('window.scriptResults=[1,"1"];document.body.innerHTML="<b id=status>old</b>";true');
    $panel->awaitScriptText('1');
    expect($page->script('window.scriptResults.length'))->toBe(0);
    $page->script('setTimeout(()=>document.querySelector("#status").textContent="new",120);true');
    $panel->awaitRemoval('status','old');
    expect($panel->titleOf('#status'))->toBe('new');
});

it('waits for the path to change and then runs the returned action', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('history.replaceState(null,"","/edit");document.body.innerHTML="<button id=redirect>Go</button><button id=confirm>Confirm</button>";document.querySelector("#redirect").onclick=()=>setTimeout(()=>history.replaceState(null,"","/view?from=/edit"),180);document.querySelector("#confirm").onclick=()=>document.title=location.pathname;true');
    $panel->exitEditor();
    expect($page->script('document.title'))->toBe('/view');
});

it('captures the row count once and clicks each original match by index', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('document.body.innerHTML="<div class=row><button>A</button></div><div class=row><button>B</button></div>";window.clicked="";document.onclick=e=>{window.clicked+=e.target.textContent;if(window.clicked==="A")document.body.appendChild(document.querySelector(".row").cloneNode(true))};true');
    $panel->clickRows('.row');
    expect($page->script('window.clicked'))->toBe('AB');
});

it('waits for the exact locator count before filling the captured range', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('document.body.innerHTML="<input class=code><input id=ignore>";setTimeout(()=>document.body.insertAdjacentHTML("beforeend","<input class=code>"),150);true');
    $panel->requireCount(2)->awaitCodeCount(1)->fillCodes('0042');
    expect($page->script('Array.from(document.querySelectorAll("input"),i=>i.value).join(",")'))->toBe('0042,,0042');
});

it('waits for the optional trigger then chooses from current visibility', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('document.body.innerHTML="<button id=fallback>Other</button>";document.onclick=e=>document.title=e.target.id;setTimeout(()=>document.body.insertAdjacentHTML("beforeend","<button id=primary>First</button>"),100);true');
    $panel->chooseTrigger();
    expect($page->script('document.title'))->toBe('primary');
    $page->script('document.querySelector("#primary").remove();true');
    $panel->chooseTrigger();
    expect($page->script('document.title'))->toBe('fallback');
});

it('prioritizes the expected toast before checking the rejection modal', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('document.body.innerHTML="<input id=signal><b id=rejection> Denied </b>";document.querySelector("#signal").oninput=e=>{if(e.target.value==="success")document.body.insertAdjacentHTML("beforeend","<b id=toast>Done</b>")};true');
    $page->fill('#signal',\Tests\Pages\PendingJobs::toastSignal());
    $panel->waitForToast('#toast');
    $page->assertVisible('#toast');
});

it('exports post-test locals and distinguishes an exact path from a prefix', function () {
    $tries=0;
    do {
        $tries++;
        $key='row'.$tries;
    } while ($tries<2);
    expect($key)->toBe('row2');
    do {
        $finalKey=$key;
        if ($tries===2) break;
    } while (false);
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('history.replaceState(null,"","/rows/row20");setTimeout(()=>history.replaceState(null,"","/rows/row2?from=/rows#row"),120);true');
    $panel->waitForExactPath('/rows/row2')->requirePath($finalKey);
    expect($page->script('location.hash'))->toBe('#row');
});

it('selects by label then waits for a nullable script to return the exact locale', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('document.body.innerHTML="<select id=language><option value=es>Español</option><option value=en>English</option></select>";document.querySelector("#language").onchange=e=>setTimeout(()=>window.currentLocale=e.target.value,150);true');
    $panel->verifyLanguage('Español')->chooseLanguage('English')->verifyLocale('en')->verifyLanguage('English');
    $panel->requireNoEditors();
    expect($page->script('window.currentLocale'))->toBe('en');
});

it('requires a nonempty subset of choices', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('window.choices=[1,"2",1]');
    if (\Tests\Pages\PendingJobs::paused()) {
        $page->script('window.choices=[]');
    }
    $panel->requireChoices();
});

it('rejects a single unexpected choice', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('window.choices=[2]');
    if (\Tests\Pages\PendingJobs::paused()) {
        $page->script('window.choices=[2,3]');
    }
    $panel->requireChoices();
});

it('polls a captured page and returns the same matching text', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('window.reads=0');
    $result=$panel->waitForBackend(function () use ($panel): ?string {
        $title=$panel->sampleTitle();
        return str_contains($title,'Ready') ? $title : null;
    },'the ready title');
    expect($result)->toBe('Ready now');
    expect($page->script('window.reads'))->toBe(2);
});

it('waits through absent intermediate offsets without losing false or zero', function () {
    $page=visit('/');
    $page->script('window.attempts=0');
    $row=waitForReadyRow($page);
    $rows=[$row,null,['ready'=>false]];
    expect($rows[0]['count'] ?? 99)->toBe(0);
    expect($rows[1]['ready'] ?? 'missing')->toBe('missing');
    expect($rows[2]['ready'] ?? true)->toBeFalse();
    expect($rows[3]['ready']['key'] ?? 'absent')->toBe('absent');
    expect($page->script('window.attempts'))->toBe(2);
});

it('reports the requested menu option after retry exhaustion', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('document.body.innerHTML="<button id=toggle></button><button id=choice></button>";true');
    if (\Tests\Pages\PendingJobs::paused()) {
        $page->script('document.querySelector("#choice").remove();true');
    }
    $option=$page->script('"#choice"');
    $panel->openOption('#toggle',$option,2);
    $page->assertVisible('#choice');
});

it('reports a formatted failure after the final menu cleanup', function () {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('window.closedMenus=0;document.body.innerHTML="<button id=portal></button><b>Pick</b>";true');
    if (\Tests\Pages\PendingJobs::paused()) {
        $page->script('document.querySelector("b").remove();true');
    }
    $panel->chooseInPortal('#portal','Pick');
    expect($page->script('window.picked'))->toBe('Pick');
});

it('reports visible options or a closed menu on script timeout', function (string $other) {
    $page=visit('/');
    $panel=new BrowserPanel($page);
    $page->script('document.body.innerHTML="<b>Ready</b>";true');
    if (\Tests\Pages\PendingJobs::paused()) {
        $page->script('document.querySelector("b").textContent='.json_encode($other,JSON_THROW_ON_ERROR));
    }
    $panel->choose('Ready',0.15);
    expect($page->script('window.picked'))->toBe('Ready');
})->with([[''],['Different']]);

it('observes direct console logs in the initial document', function () {
    $page=visit('/');
    if (\Tests\Pages\PendingJobs::paused()) {
        $page->script('console.log("fixture");true');
    }
    $page->assertNoConsoleLogs();
});

it('observes script errors in the new document', function () {
    $page=visit('/');
    $page->reload();
    if (\Tests\Pages\PendingJobs::paused()) {
        $page->script('window.dispatchEvent(new ErrorEvent("error"));true');
    }
    $page->assertNoJavaScriptErrors();
});

it('reports the bound disabled button after polling', function () {
    $page=visit('/');
    $page->script('window.calls=0;document.body.innerHTML="<button id=checkout disabled>Pay</button>"');
    if (!\Tests\Pages\PendingJobs::paused()) {
        $page->script('setTimeout(()=>document.querySelector("button").disabled=false,80);true');
    }
    $panel=new BrowserPanel($page);
    $panel->waitUntilEnabled($page->script('++window.calls; "#checkout"'),0.6);
    expect($page->script('window.calls'))->toBe(1);
});

it('reports the final text when containment expires', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<b id=stage>Waiting</b>";true');
    if (!\Tests\Pages\PendingJobs::paused()) {
        $page->script('document.querySelector("b").innerText="Done";true');
    }
    $panel=new BrowserPanel($page);
    $panel->waitForTextIn('#stage','Done',0.2);
    $page->assertVisible('#stage');
});

it('reports the current route when navigation expires', function () {
    $page=visit('/');
    $page->script('history.pushState(null,"","/pending");true');
    if (!\Tests\Pages\PendingJobs::paused()) {
        $page->script('history.pushState(null,"","/finished");true');
    }
    $panel=new BrowserPanel($page);
    $panel->waitForPath('/finished',0.2);
    $page->assertPathIs('/finished');
});

it('rejects a non frame without using the parent document', function () {
    $page=visit('/');
    $page->script('document.body.innerHTML="<div id=child>12.75</div>";true');
    if (!\Tests\Pages\PendingJobs::paused()) {
        $page->script('document.body.innerHTML="<iframe id=child></iframe>";document.querySelector("iframe").srcdoc="12.75";true');
    }
    $page->withinFrame('#child',fn ($frame)=>$frame->assertSee(12.75));
});

it('reports critical accessibility issues', function () {
    $page=visit('/');
    $page->script('document.documentElement.lang="en";document.title="Test";document.body.innerHTML="<main><h1>Title</h1></main>";true');
    if (\Tests\Pages\PendingJobs::paused()) {
        $page->script('document.querySelector("main").insertAdjacentHTML("beforeend","<button id=empty></button>");true');
    }
    $page->assertNoAccessibilityIssues(0);
});

it('reports serious accessibility issues', function () {
    $page=visit('/');
    $page->script('document.documentElement.lang="en";document.title="Test";document.body.innerHTML="<main><h1>Title</h1></main>";true');
    if (\Tests\Pages\PendingJobs::paused()) {
        $page->script('document.querySelector("main").insertAdjacentHTML("beforeend","<button id=late tabindex=2>Save</button>");true');
    }
    $page->assertNoAccessibilityIssues(1);
});

it('reports moderate accessibility issues', function () {
    $page=visit('/');
    $page->script('document.documentElement.lang="en";document.title="Test";document.body.innerHTML="<main><h1>Title</h1></main>";true');
    if (\Tests\Pages\PendingJobs::paused()) {
        $page->script('document.querySelector("main").insertAdjacentHTML("beforeend","<h3 id=skipped>Details</h3>");true');
    }
    $page->assertNoAccessibilityIssues(2);
});

it('reports minor accessibility issues', function () {
    $page=visit('/');
    $page->script('document.documentElement.lang="en";document.title="Test";document.body.innerHTML="<main><h1>Title</h1></main>";true');
    if (\Tests\Pages\PendingJobs::paused()) {
        $page->script('document.querySelector("main").insertAdjacentHTML("beforeend","<h2 id=empty></h2>");true');
    }
    $page->assertNoAccessibilityIssues(3);
});

it('reports service exceptions without payloads', function () {
    $page=visit('/');
    $page->assertPathIs('/');
    \Tests\Pages\PendingJobs::inspectQueue();
});
