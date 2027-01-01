//! The pages, the calls that each gets, one a line, and where the hosts differ.

pub struct Case {
    pub name: &'static str,
    /// The options of the browser context.
    pub options: &'static str,
    pub page: &'static str,
    /// Each is `["method",[arguments]]`.
    pub calls: &'static str,
}

/// Those that end with a call that the direct engine lacks, so the case is one for Playwright. What
/// goes before that call has to be the same on both.
pub const LACKING: &[(&str, &str)] = &[
    ("an option that is not here", "open"),
    ("a selector that is wrong", "click"),
    ("a selector by its place", "assertVisible"),
    ("a selector that enters a frame", "assertSeeIn"),
    ("a name with quotes", "click"),
    ("a frame", "frame"),
    ("a script on all matches", "locator.evaluateAll"),
    ("a tap", "locator.tap"),
    ("a selection of text", "locator.selectText"),
    // Playwright empties the field and goes on.
    ("a date that is none", "fill"),
    // Playwright does nothing and says nothing.
    ("files for a text field", "attach"),
    // Playwright sometimes takes the end of the first navigation for that of the reload.
    ("a reload while the page leaves", "refresh"),
];

/// The calls that have another answer, on purpose, and whether each host does them: Playwright, and the direct
/// engine.
pub const DIFFERENT: &[(&str, &str, [bool; 2])] = &[
    // Both fail, each with the words of its language for a value that is no text.
    ("not a text", "fill", [false, false]),
    ("not a text", "assertPathIs", [false, false]),
    ("not a text", "assertPortIs", [false, false]),
    ("not a text", "assertScript", [false, false]),
    ("values that JSON lacks", "script", [false, false]),
    ("values that JSON lacks", "assertScript", [false, false]),
    // PHP gives the page back, and not this value.
    ("init scripts", "addInitScript", [true, true]),
    // Playwright counts the matches with the functions of the page, which finds none here.
    (
        "a page that changes its functions",
        "assertSee",
        [false, true],
    ),
    (
        "a page that changes its functions",
        "assertCount",
        [false, true],
    ),
];

/// The calls that can't fail in a page that is there.
pub const NEVER_FAIL: &[&str] = &[
    "addInitScript",
    "content",
    "locator.allInnerTexts",
    "locator.allTextContents",
    "locator.count",
    "resize",
    "title",
    "url",
];

#[rustfmt::skip]
pub const CASES: &[Case] = &[
    Case {
        name: "fields",
        options: r####"{}"####,
        page: r####"<h1 id=heading>Heading</h1><input id=name name=full_name data-test=name-box data-kind=person><textarea id=notes name=notes></textarea>
<select id=color name=color><option value=r>Red</option><option value=g>Green</option><option value=b disabled>Blue</option></select><select id=many multiple><option>One</option><option>Two</option><option>Three</option></select>
<input type=checkbox name=terms id=terms><input type=checkbox id=partial><script>document.querySelector('#partial').indeterminate=true</script>
<input type=radio name=size value=S><input type=radio name=size value=L><input name=locked id=locked disabled><input id=fixed readonly value=fixed>
<button id=save onclick="out.textContent='saved'">Save</button><button name=named onclick="out.textContent='named'">Text</button><button disabled>Closed</button>
<p onclick="out.textContent='first'">Repeated</p><p onclick="out.textContent='second'">Repeated</p><p id=hidden style=display:none>Hidden text</p>
<section id=copies><span hidden>Multiple</span><span>Multiple</span></section><ul id=list><li>One item</li><li>Two items</li><li>Three</li></ul><a href=/other>Next page</a><output id=out></output><i id=empty></i>"####,
        calls: r####"
["fill",["full_name","Ana"]]
["value",["#name"]]
["type",["@name-box",5]]
["value",["name"]]
["append",["name"," más"]]
["assertValue",["full_name","5 más"]]
["assertValue",["full_name","5"]]
["assertValueIsNot",["full_name","5"]]
["assertValueIsNot",["full_name","5 más"]]
["fill",["name",null]]
["value",["name"]]
["fill",["name",2.0]]
["value",["name"]]
["clear",["name"]]
["value",["name"]]
["clear",["#absent"]]
["typeSlowly",["notes","ab\nc é",1]]
["value",["notes"]]
["typeSlowly",["#absent","a",1]]
["fill",["locked","x"]]
["fill",["#fixed","x"]]
["fill",["#list","x"]]
["append",["#list","x"]]
["value",["#list"]]
["type",["li","x"]]
["fill",["@absent","x"]]
"####,
    },
    Case {
        name: "clicks",
        options: r####"{}"####,
        page: r####"<h1 id=heading>Heading</h1><input id=name name=full_name data-test=name-box data-kind=person><textarea id=notes name=notes></textarea>
<select id=color name=color><option value=r>Red</option><option value=g>Green</option><option value=b disabled>Blue</option></select><select id=many multiple><option>One</option><option>Two</option><option>Three</option></select>
<input type=checkbox name=terms id=terms><input type=checkbox id=partial><script>document.querySelector('#partial').indeterminate=true</script>
<input type=radio name=size value=S><input type=radio name=size value=L><input name=locked id=locked disabled><input id=fixed readonly value=fixed>
<button id=save onclick="out.textContent='saved'">Save</button><button name=named onclick="out.textContent='named'">Text</button><button disabled>Closed</button>
<p onclick="out.textContent='first'">Repeated</p><p onclick="out.textContent='second'">Repeated</p><p id=hidden style=display:none>Hidden text</p>
<section id=copies><span hidden>Multiple</span><span>Multiple</span></section><ul id=list><li>One item</li><li>Two items</li><li>Three</li></ul><a href=/other>Next page</a><output id=out></output><i id=empty></i>"####,
        calls: r####"
["click",["Save"]]
["text",["#out"]]
["press",["named"]]
["text",["#out"]]
["click",["Repeated"]]
["text",["#out"]]
["click",["save"]]
["click",["SAVE"]]
["press",["Closed"]]
["click",["li"]]
["click",["#list > li"]]
["rightClick",["#save"]]
["rightClick",["#hidden"]]
["hover",["#save"]]
["hover",["#hidden"]]
["pressAndWaitFor",["Save",0.05]]
["pressAndWaitFor",["Absent",0.05]]
["click",["Save",{"clickCount":2}]]
["click",["#name",{"modifiers":["Shift"]}]]
["click",["#name",{"button":"right"}]]
["click",["#hidden",{"force":true}]]
["click",["Next page"]]
["url",[]]
["assertPathIs",["/other"]]
"####,
    },
    Case {
        name: "choices",
        options: r####"{}"####,
        page: r####"<h1 id=heading>Heading</h1><input id=name name=full_name data-test=name-box data-kind=person><textarea id=notes name=notes></textarea>
<select id=color name=color><option value=r>Red</option><option value=g>Green</option><option value=b disabled>Blue</option></select><select id=many multiple><option>One</option><option>Two</option><option>Three</option></select>
<input type=checkbox name=terms id=terms><input type=checkbox id=partial><script>document.querySelector('#partial').indeterminate=true</script>
<input type=radio name=size value=S><input type=radio name=size value=L><input name=locked id=locked disabled><input id=fixed readonly value=fixed>
<button id=save onclick="out.textContent='saved'">Save</button><button name=named onclick="out.textContent='named'">Text</button><button disabled>Closed</button>
<p onclick="out.textContent='first'">Repeated</p><p onclick="out.textContent='second'">Repeated</p><p id=hidden style=display:none>Hidden text</p>
<section id=copies><span hidden>Multiple</span><span>Multiple</span></section><ul id=list><li>One item</li><li>Two items</li><li>Three</li></ul><a href=/other>Next page</a><output id=out></output><i id=empty></i>"####,
        calls: r####"
["select",["color","Green"]]
["value",["color"]]
["assertSelected",["color","g"]]
["assertSelected",["color","r"]]
["assertNotSelected",["color","r"]]
["assertNotSelected",["color","g"]]
["select",["color","r"]]
["value",["color"]]
["select",["color","Black"]]
["select",["color","b"]]
["select",["#many",["One","Three"]]]
["script",["[...document.querySelector('#many').selectedOptions].map(o=>o.value)"]]
["select",["#name","x"]]
["check",["terms"]]
["assertChecked",["terms"]]
["assertNotChecked",["terms"]]
["check",["terms"]]
["uncheck",["terms"]]
["assertNotChecked",["terms"]]
["assertChecked",["terms"]]
["check",["#name"]]
["uncheck",["#name"]]
["check",["#absent"]]
["assertRadioNotSelected",["size"]]
["radio",["size","L"]]
["radio",["size","XL"]]
["assertRadioSelected",["size","L"]]
["assertRadioSelected",["size","S"]]
["assertRadioNotSelected",["size","S"]]
["assertRadioNotSelected",["size","L"]]
["assertRadioNotSelected",["size"]]
["assertIndeterminate",["#partial"]]
["assertIndeterminate",["#terms"]]
["assertIndeterminate",["#absent"]]
"####,
    },
    Case {
        name: "what shows",
        options: r####"{}"####,
        page: r####"<h1 id=heading>Heading</h1><input id=name name=full_name data-test=name-box data-kind=person><textarea id=notes name=notes></textarea>
<select id=color name=color><option value=r>Red</option><option value=g>Green</option><option value=b disabled>Blue</option></select><select id=many multiple><option>One</option><option>Two</option><option>Three</option></select>
<input type=checkbox name=terms id=terms><input type=checkbox id=partial><script>document.querySelector('#partial').indeterminate=true</script>
<input type=radio name=size value=S><input type=radio name=size value=L><input name=locked id=locked disabled><input id=fixed readonly value=fixed>
<button id=save onclick="out.textContent='saved'">Save</button><button name=named onclick="out.textContent='named'">Text</button><button disabled>Closed</button>
<p onclick="out.textContent='first'">Repeated</p><p onclick="out.textContent='second'">Repeated</p><p id=hidden style=display:none>Hidden text</p>
<section id=copies><span hidden>Multiple</span><span>Multiple</span></section><ul id=list><li>One item</li><li>Two items</li><li>Three</li></ul><a href=/other>Next page</a><output id=out></output><i id=empty></i>"####,
        calls: r####"
["assertSee",["heading"]]
["assertSee",["Hidden text"]]
["assertSee",["Multiple"]]
["assertSee",["Absent"]]
["waitForText",["Heading"]]
["waitForText",["Hidden text"]]
["assertDontSee",["Hidden text"]]
["assertDontSee",["Heading"]]
["assertDontSee",["Multiple"]]
["assertSeeIn",["#copies","Multiple"]]
["assertSeeIn",["#list","Heading"]]
["assertSeeIn",["#absent","Heading"]]
["assertDontSeeIn",["#list","Heading"]]
["assertDontSeeIn",["#copies","Multiple"]]
["assertDontSeeIn",["#absent","Multiple"]]
["assertSeeAnythingIn",["#list"]]
["assertSeeAnythingIn",["#empty"]]
["assertSeeNothingIn",["#empty"]]
["assertSeeNothingIn",["#list"]]
["assertCount",["#list > li",3]]
["assertCount",["#list > li",2]]
["assertCount",["#list > li","3"]]
["assertCount",["Repeated",2]]
["assertCount",["#absent",0]]
["assertCount",["absent",0]]
["assertPresent",["full_name"]]
["assertPresent",["Repeated"]]
["assertPresent",["Repea"]]
["assertPresent",["#hidden"]]
["assertPresent",["it's"]]
["assertNotPresent",["Repea"]]
["assertNotPresent",["#hidden"]]
["assertNotPresent",["#absent"]]
["assertNotPresent",[""]]
["assertVisible",["#list"]]
["assertVisible",["#hidden"]]
["assertVisible",["Repeated"]]
["assertVisible",["li"]]
["assertVisible",["#list > li"]]
["assertMissing",["#hidden"]]
["assertMissing",["#absent"]]
["assertMissing",["#list"]]
["assertMissing",["#list > li"]]
["assertSeeLink",["Next page"]]
["assertSeeLink",["Nowhere"]]
["assertDontSeeLink",["Nowhere"]]
["assertDontSeeLink",["Next page"]]
["text",["#list"]]
["text",["#absent"]]
"####,
    },
    Case {
        name: "attributes and states",
        options: r####"{}"####,
        page: r####"<h1 id=heading>Heading</h1><input id=name name=full_name data-test=name-box data-kind=person><textarea id=notes name=notes></textarea>
<select id=color name=color><option value=r>Red</option><option value=g>Green</option><option value=b disabled>Blue</option></select><select id=many multiple><option>One</option><option>Two</option><option>Three</option></select>
<input type=checkbox name=terms id=terms><input type=checkbox id=partial><script>document.querySelector('#partial').indeterminate=true</script>
<input type=radio name=size value=S><input type=radio name=size value=L><input name=locked id=locked disabled><input id=fixed readonly value=fixed>
<button id=save onclick="out.textContent='saved'">Save</button><button name=named onclick="out.textContent='named'">Text</button><button disabled>Closed</button>
<p onclick="out.textContent='first'">Repeated</p><p onclick="out.textContent='second'">Repeated</p><p id=hidden style=display:none>Hidden text</p>
<section id=copies><span hidden>Multiple</span><span>Multiple</span></section><ul id=list><li>One item</li><li>Two items</li><li>Three</li></ul><a href=/other>Next page</a><output id=out></output><i id=empty></i>"####,
        calls: r####"
["attribute",["#name","data-kind"]]
["attribute",["#name","title"]]
["attribute",["#absent","title"]]
["assertAttribute",["#name","data-kind","person"]]
["assertAttribute",["#name","data-kind","pet"]]
["assertAttribute",["#name","title",null]]
["assertDataAttribute",["#name","kind","person"]]
["assertDataAttribute",["#name","kind","pet"]]
["assertAriaAttribute",["#name","label","x"]]
["script",["document.querySelector('#name').setAttribute('aria-label','x')"]]
["assertAriaAttribute",["#name","label","x"]]
["assertAttributeMissing",["#name","title"]]
["assertAttributeMissing",["#name","data-kind"]]
["assertAttributeContains",["#name","data-kind","ers"]]
["assertAttributeContains",["#name","data-kind","zz"]]
["assertAttributeContains",["#name","title","zz"]]
["assertAttributeDoesntContain",["#name","data-kind","zz"]]
["assertAttributeDoesntContain",["#name","title","zz"]]
["assertAttributeDoesntContain",["#name","data-kind","ers"]]
["assertEnabled",["full_name"]]
["assertEnabled",["locked"]]
["assertDisabled",["locked"]]
["assertDisabled",["full_name"]]
["assertButtonEnabled",["Save"]]
["assertButtonEnabled",["Closed"]]
["assertButtonDisabled",["Closed"]]
["assertButtonDisabled",["Save"]]
["click",["#name"]]
["assertFocused",["#name"]]
["assertFocused",["#notes"]]
["assertNotFocused",["#notes"]]
["assertNotFocused",["#name"]]
"####,
    },
    Case {
        name: "markup",
        options: r####"{}"####,
        page: r####"<h1 id=heading>Heading</h1><input id=name name=full_name data-test=name-box data-kind=person><textarea id=notes name=notes></textarea>
<select id=color name=color><option value=r>Red</option><option value=g>Green</option><option value=b disabled>Blue</option></select><select id=many multiple><option>One</option><option>Two</option><option>Three</option></select>
<input type=checkbox name=terms id=terms><input type=checkbox id=partial><script>document.querySelector('#partial').indeterminate=true</script>
<input type=radio name=size value=S><input type=radio name=size value=L><input name=locked id=locked disabled><input id=fixed readonly value=fixed>
<button id=save onclick="out.textContent='saved'">Save</button><button name=named onclick="out.textContent='named'">Text</button><button disabled>Closed</button>
<p onclick="out.textContent='first'">Repeated</p><p onclick="out.textContent='second'">Repeated</p><p id=hidden style=display:none>Hidden text</p>
<section id=copies><span hidden>Multiple</span><span>Multiple</span></section><ul id=list><li>One item</li><li>Two items</li><li>Three</li></ul><a href=/other>Next page</a><output id=out></output><i id=empty></i>"####,
        calls: r####"
["title",[]]
["assertTitle",["Case"]]
["assertTitle",["Ca"]]
["assertTitleContains",["as"]]
["assertTitleContains",["zz"]]
["assertSourceHas",["<ul id=\"list\">"]]
["assertSourceHas",["<table"]]
["assertSourceMissing",["<table"]]
["assertSourceMissing",["<ul id=\"list\">"]]
["assertSourceInHas",["#list","<li>"]]
["assertSourceInHas",["#list","<b>"]]
["assertSourceInMissing",["#list","<b>"]]
["assertSourceInMissing",["#list","<li>"]]
["content",[]]
"####,
    },
    Case {
        name: "the address",
        options: r####"{}"####,
        page: r####"<h1 id=heading>Heading</h1><input id=name name=full_name data-test=name-box data-kind=person><textarea id=notes name=notes></textarea>
<select id=color name=color><option value=r>Red</option><option value=g>Green</option><option value=b disabled>Blue</option></select><select id=many multiple><option>One</option><option>Two</option><option>Three</option></select>
<input type=checkbox name=terms id=terms><input type=checkbox id=partial><script>document.querySelector('#partial').indeterminate=true</script>
<input type=radio name=size value=S><input type=radio name=size value=L><input name=locked id=locked disabled><input id=fixed readonly value=fixed>
<button id=save onclick="out.textContent='saved'">Save</button><button name=named onclick="out.textContent='named'">Text</button><button disabled>Closed</button>
<p onclick="out.textContent='first'">Repeated</p><p onclick="out.textContent='second'">Repeated</p><p id=hidden style=display:none>Hidden text</p>
<section id=copies><span hidden>Multiple</span><span>Multiple</span></section><ul id=list><li>One item</li><li>Two items</li><li>Three</li></ul><a href=/other>Next page</a><output id=out></output><i id=empty></i>"####,
        calls: r####"
["navigate",["/other?tag=a&list[]=1&list[]=2&empty=&a.b=1&x=1&x=2#part"]]
["assertPathIs",["/other"]]
["assertPathIs",["/o*r"]]
["assertPathIs",["/Other"]]
["assertPathIs",["/o.her"]]
["assertPathIsNot",["/form"]]
["assertPathIsNot",["/other"]]
["assertPathBeginsWith",["/ot"]]
["assertPathBeginsWith",[""]]
["assertPathBeginsWith",["/x"]]
["assertPathEndsWith",["er"]]
["assertPathEndsWith",["/o"]]
["assertPathContains",["the"]]
["assertPathContains",["zz"]]
["assertQueryStringHas",["tag"]]
["assertQueryStringHas",["tag","a"]]
["assertQueryStringHas",["tag","b"]]
["assertQueryStringHas",["list"]]
["assertQueryStringHas",["list","1"]]
["assertQueryStringHas",["empty",""]]
["assertQueryStringHas",["a_b","1"]]
["assertQueryStringHas",["x","2"]]
["assertQueryStringHas",["other"]]
["assertQueryStringMissing",["other"]]
["assertQueryStringMissing",["tag"]]
["assertFragmentIs",["part"]]
["assertFragmentIs",["p*"]]
["assertFragmentIs",["other"]]
["assertFragmentIsNot",["other"]]
["assertFragmentIsNot",["part"]]
["assertFragmentBeginsWith",["pa"]]
["assertFragmentBeginsWith",["x"]]
["assertSchemeIs",["http"]]
["assertSchemeIs",["https"]]
["assertSchemeIsNot",["https"]]
["assertSchemeIsNot",["http"]]
["assertHostIs",["127.0.0.1"]]
["assertHostIs",["localhost"]]
["assertHostIsNot",["localhost"]]
["assertHostIsNot",["127.0.0.1"]]
["assertPortIs",["*"]]
["assertPortIs",["81"]]
["assertPortIsNot",["81"]]
["assertUrlIs",["/other"]]
["assertUrlIs",["http://127.0.0.1:*/other"]]
["assertUrlIs",["/othe"]]
["assertUrlIs",["http://127.0.0.1:1/other"]]
["script",["location.hash='#next'"]]
["assertFragmentIs",["next"]]
["script",["history.pushState({},'','/pushed')"]]
["assertPathIs",["/pushed"]]
"####,
    },
    Case {
        name: "scripts",
        options: r####"{}"####,
        page: r####"<h1 id=heading>Heading</h1><input id=name name=full_name data-test=name-box data-kind=person><textarea id=notes name=notes></textarea>
<select id=color name=color><option value=r>Red</option><option value=g>Green</option><option value=b disabled>Blue</option></select><select id=many multiple><option>One</option><option>Two</option><option>Three</option></select>
<input type=checkbox name=terms id=terms><input type=checkbox id=partial><script>document.querySelector('#partial').indeterminate=true</script>
<input type=radio name=size value=S><input type=radio name=size value=L><input name=locked id=locked disabled><input id=fixed readonly value=fixed>
<button id=save onclick="out.textContent='saved'">Save</button><button name=named onclick="out.textContent='named'">Text</button><button disabled>Closed</button>
<p onclick="out.textContent='first'">Repeated</p><p onclick="out.textContent='second'">Repeated</p><p id=hidden style=display:none>Hidden text</p>
<section id=copies><span hidden>Multiple</span><span>Multiple</span></section><ul id=list><li>One item</li><li>Two items</li><li>Three</li></ul><a href=/other>Next page</a><output id=out></output><i id=empty></i>"####,
        calls: r####"
["script",["1 + 1"]]
["script",["1.5"]]
["script",["1e21"]]
["script",["-0"]]
["script",["NaN"]]
["script",["1/0"]]
["script",["'a\\u2028\"b'"]]
["script",["null"]]
["script",["undefined"]]
["script",["() => ({ b: [1, null, undefined, () => 1], a: 'x', u: undefined, f: () => 1, s: Symbol('x'), 2: 'two', 1: 'one' })"]]
["script",["async () => { await new Promise(done => setTimeout(done, 20)); return 'late' }"]]
["script",["function () { return this === window }"]]
["script",["new Promise(done => done([1]))"]]
["script",["({ d: new Date(0), i: new Date(NaN), r: /a/g, u: new URL('http://a.test/'), m: new Map([[1, 2]]), s: new Set([1]), t: new Uint8Array([1, 2]), b: new ArrayBuffer(2) })"]]
["script",["new Error('no')"]]
["script",["[new Int8Array([-1]), new Uint8ClampedArray([300]), new Int16Array([-2]), new Uint16Array([65535]), new Int32Array([-3]), new Uint32Array([4294967295]), new Float32Array([0.1]), new Float64Array([0.1, NaN]), new Uint8Array(0), new Uint8Array([1, 2, 3]).subarray(1), new DataView(new ArrayBuffer(1))]"]]
["script",["new BigInt64Array([1n])"]]
["script",["[document.body, document, window]"]]
["script",["10n"]]
["script",["(() => { const b = {x: 1}; return [b, b] })()"]]
["script",["({ toJSON() { return 'mine' } })"]]
["script",["class A { constructor() { this.x = 1 } get y() { return 2 } } new A()"]]
["script",["() => missing.name"]]
["script",["throw new Error('thrown')"]]
["script",["return 1"]]
["script",["let x = 1; x + 1"]]
["script",["Promise.reject(new Error('later'))"]]
["script",["Promise.reject('text')"]]
["script",["new Promise(() => {})"]]
["evaluate",["document.title"]]
["evaluate",["missing()"]]
["evaluate",["if (true) { 5 }"]]
["evaluate",["{ a: 1 }"]]
["evaluate",["navigator.userActivation.isActive"]]
"####,
    },
    Case {
        name: "checks of scripts",
        options: r####"{}"####,
        page: r####"<h1 id=heading>Heading</h1><input id=name name=full_name data-test=name-box data-kind=person><textarea id=notes name=notes></textarea>
<select id=color name=color><option value=r>Red</option><option value=g>Green</option><option value=b disabled>Blue</option></select><select id=many multiple><option>One</option><option>Two</option><option>Three</option></select>
<input type=checkbox name=terms id=terms><input type=checkbox id=partial><script>document.querySelector('#partial').indeterminate=true</script>
<input type=radio name=size value=S><input type=radio name=size value=L><input name=locked id=locked disabled><input id=fixed readonly value=fixed>
<button id=save onclick="out.textContent='saved'">Save</button><button name=named onclick="out.textContent='named'">Text</button><button disabled>Closed</button>
<p onclick="out.textContent='first'">Repeated</p><p onclick="out.textContent='second'">Repeated</p><p id=hidden style=display:none>Hidden text</p>
<section id=copies><span hidden>Multiple</span><span>Multiple</span></section><ul id=list><li>One item</li><li>Two items</li><li>Three</li></ul><a href=/other>Next page</a><output id=out></output><i id=empty></i>"####,
        calls: r####"
["assertScript",["document.title","Case"]]
["assertScript",["() => document.title","Case"]]
["assertScript",["document.title === 'Case'",true]]
["assertScript",["1 + 1",2]]
["assertScript",["1 + 1","2"]]
["assertScript",["1 + 1",2.0]]
["assertScript",["1",true]]
["assertScript",["[1, 2]",[1,2]]]
["assertScript",["[1, 2]",[2,1]]]
["assertScript",["({ a: 1, b: 2 })",{"a":1,"b":2}]]
["assertScript",["({ a: 1, b: 2 })",{"b":2,"a":1}]]
["assertScript",["window.unknown",null]]
["assertScript",["[undefined]",[null]]]
["assertScript",["({ a: undefined })",{"a":null}]]
["assertScript",["NaN",null]]
["assertScript",["new Date(0)","1970-01-01T00:00:00.000Z"]]
["assertScript",["new Date(0)",[]]]
["assertScript",["new URL('http://a.test/')","http://a.test/"]]
["assertScript",["document.body","ref: <Node>"]]
["assertScript",["function() { return 3 }",3]]
["assertScript",["return 3",3]]
["assertScript",["missing.name",null]]
["assertScript",["({})",[]]]
["assertScript",["new Uint8Array([1, 2])",[1,2]]]
["assertScript",["new Uint8Array([1, 2])",[]]]
"####,
    },
    Case {
        name: "what comes later",
        options: r####"{}"####,
        page: r####"<p id=early>Early</p><button id=b disabled>Go</button><script>setTimeout(()=>{window.ready=true;document.querySelector('#early').remove();document.body.insertAdjacentHTML('beforeend','<p id=late>Arrived</p>');b.disabled=false;document.title='Later'},250)</script>"####,
        calls: r####"
["assertSee",["Arrived"]]
["assertMissing",["#early"]]
["refresh",[]]
["assertNotPresent",["#early"]]
["refresh",[]]
["assertScript",["window.ready",true]]
["refresh",[]]
["click",["Go"]]
["refresh",[]]
["assertTitle",["Later"]]
["refresh",[]]
["assertCount",["#late",1]]
["refresh",[]]
["waitForFunction",["window.ready"]]
["refresh",[]]
["waitForFunction",["() => window.ready"]]
["waitForFunction",["window.never"]]
["waitForFunction",["async () => false"]]
["waitForFunction",["missing.name"]]
["refresh",[]]
["waitForSelector",["#late",{}]]
["waitForSelector",["#early",{"state":"detached"}]]
["waitForSelector",["#early",{"state":"hidden"}]]
["waitForSelector",["#late",{"state":"hidden"}]]
["waitForSelector",["#early"]]
["waitForSelector",["#early",{"timeout":100}]]
["waitForSelector",["p",{"strict":true}]]
["waitForSelector",["#late",{"state":"attached"}]]
["refresh",[]]
["locator",[[["locator",["#late"]]],"waitFor",[]]]
["locator",[[["locator",["#early"]]],"waitFor",[{"state":"hidden"}]]]
["locator",[[["locator",["#early"]]],"waitFor",[{"state":"visible","timeout":100}]]]
["locator",[[["locator",["p"]]],"waitFor",[{"state":"hidden"}]]]
"####,
    },
    Case {
        name: "keys",
        options: r####"{}"####,
        page: r####"<input id=a><textarea id=t></textarea><p id=seen></p><script>for (const id of ['a','t']) for (const type of ['keydown','keyup','keypress']) document.getElementById(id).addEventListener(type, e => seen.textContent += `${type[3]}:${e.key}/${e.code}/${e.keyCode}/${e.location}${e.shiftKey?'S':''}${e.ctrlKey?'C':''}${e.altKey?'A':''}${e.repeat?'R':''} `)</script>"####,
        calls: r####"
["keys",["#a","A"]]
["keys",["#a",["b","Shift+c","Shift+KeyD","Digit1","Shift+Digit1","-","Shift+Minus","+","Space"," "]]]
["value",["#a"]]
["text",["#seen"]]
["keys",["#a",["Home","Delete","End","Backspace"]]]
["value",["#a"]]
["keys",["#a",["Enter","Escape","F1","F12","Insert","ArrowLeft","NumpadAdd","Numpad1","NumpadEnter","ShiftRight","ControlRight","AltGraph","CapsLock"]]]
["value",["#a"]]
["text",["#seen"]]
["keys",["#a","Control+Alt+x"]]
["keys",["#a",["ControlOrMeta+a","Backspace"]]]
["value",["#a"]]
["keys",["#a","Unknown"]]
["keys",["#absent","a"]]
["fill",["#t","one"]]
["keys",["#t",["ControlOrMeta+a","ControlOrMeta+c","End","Enter","ControlOrMeta+v"]]]
["value",["#t"]]
["keys",["#t",["ControlOrMeta+a","ControlOrMeta+x"]]]
["value",["#t"]]
["keys",["#t",["ControlOrMeta+v","ControlOrMeta+z"]]]
["value",["#t"]]
["keys",["#t","Tab"]]
["script",["document.activeElement.localName"]]
["text",["#seen"]]
"####,
    },
    Case {
        name: "keys that stay down",
        options: r####"{}"####,
        page: r####"<input id=a><button id=b>Go</button><p id=seen></p><script>for (const type of ['click','keydown','keyup','contextmenu']) addEventListener(type, e => seen.textContent += `${type}:${e.key ?? ''}${e.shiftKey?'S':''}${e.ctrlKey?'C':''}${e.altKey?'A':''}${e.metaKey?'M':''}${e.repeat?'R':''} `)</script>"####,
        calls: r####"
["keyDown",["Shift"]]
["click",["#b"]]
["keyDown",["Shift"]]
["keys",["#a",["a","KeyB"]]]
["typeSlowly",["#a","cD",0]]
["fill",["#a",""]]
["hover",["#b"]]
["keyUp",["Shift"]]
["click",["#b"]]
["keyDown",["Alt"]]
["click",["#b"]]
["keyUp",["Alt"]]
["keyDown",["Nothing"]]
["keyUp",["Nothing"]]
["keyDown",["Control"]]
["click",["#b"]]
["keyUp",["Control"]]
["value",["#a"]]
["text",["#seen"]]
"####,
    },
    Case {
        name: "navigation",
        options: r####"{}"####,
        page: r####"<h1>First</h1><a href=/other>Next</a><a href=#there>Fragment</a><a href=/slow/200>Slow</a><p style=margin-top:3000px id=there>There</p>"####,
        calls: r####"
["click",["Next"]]
["assertSee",["Other"]]
["back",[]]
["assertSee",["First"]]
["forward",[]]
["assertSee",["Other"]]
["forward",[]]
["url",[]]
["navigate",["/third"]]
["navigate",["/moved"]]
["url",[]]
["navigate",["/error"]]
["assertSee",["Oops"]]
["navigate",["/file"]]
["navigate",["ftp://a.test/"]]
["navigate",["http://127.0.0.1:1/"]]
["navigate",["/slow/200",{"waitUntil":"domcontentloaded"}]]
["assertSee",["Slow"]]
["navigate",["/other",{"waitUntil":"never"}]]
["navigate",["/other#part"]]
["navigate",["/other#other"]]
["url",[]]
["waitForURL",["**/other#*"]]
["waitForURL",["**/never"]]
["script",["setTimeout(() => location.href = '/third', 100)"]]
["waitForURL",["**/third"]]
["url",[]]
["waitForEvent",["load"]]
["waitForEvent",["domcontentloaded"]]
["waitForEvent",["networkidle"]]
["waitForEvent",["nothing"]]
["waitForLoadState",[]]
["waitForLoadState",["networkidle"]]
["waitForLoadState",["nothing"]]
["wait",[null]]
"####,
    },
    Case {
        name: "late: a page that is too late",
        options: r####"{}"####,
        page: r####"<p></p>"####,
        calls: r####"
["navigate",["/slow/1200",{"timeout":100}]]
"####,
    },
    Case {
        name: "late: a page that is later than the limit",
        options: r####"{}"####,
        page: r####"<p></p>"####,
        calls: r####"
["navigate",["/slow/1200"]]
"####,
    },
    Case {
        name: "late: a reload that is too late",
        options: r####"{}"####,
        page: r####"<p></p>"####,
        calls: r####"
["navigate",["/slow/1200",{"timeout":5000}]]
["refresh",[]]
"####,
    },
    Case {
        name: "late: back to a page that is too late",
        options: r####"{}"####,
        page: r####"<p></p>"####,
        calls: r####"
["navigate",["/slow/1200",{"timeout":5000}]]
["navigate",["/other"]]
["back",[]]
"####,
    },
    Case {
        name: "late: forward to a page that is too late",
        options: r####"{}"####,
        page: r####"<p></p>"####,
        calls: r####"
["navigate",["/slow/1200",{"timeout":5000}]]
["back",[]]
["forward",[]]
"####,
    },
    Case {
        name: "a reload while the page leaves",
        options: r####"{}"####,
        page: r####"<p></p>"####,
        calls: r####"
["script",["setTimeout(() => location.href = '/slow/3000', 0)"]]
["wait",[0.1]]
["refresh",[]]
"####,
    },
    Case {
        name: "fragments",
        options: r####"{}"####,
        page: r####"<a href=#a>A</a><p id=a>Text</p>"####,
        calls: r####"
["navigate",["/p/0#a"]]
["navigate",["/p/0#b"]]
["url",[]]
["navigate",["/p/0#b"]]
["url",[]]
["back",[]]
["url",[]]
"####,
    },
    Case {
        name: "an inert form",
        options: r####"{}"####,
        page: r####"<div inert><input id=a><select id=s><option>One</option></select><button id=b>Go</button></div>"####,
        calls: r####"
["fill",["#a","x"]]
["select",["#s","One"]]
["click",["#b"]]
["hover",["#b"]]
["value",["#a"]]
["assertEnabled",["#b"]]
"####,
    },
    Case {
        name: "not a text",
        options: r####"{}"####,
        page: r####"<p></p>"####,
        calls: r####"
["fill",[null,"x"]]
["fill",[5,"x"]]
["assertPathIs",[5]]
["assertPortIs",[81]]
["assertScript",[5,5]]
"####,
    },
    Case {
        name: "values that JSON lacks",
        options: r####"{}"####,
        page: r####"<p></p>"####,
        calls: r####"
["script",["(() => { const a = {}; a.a = a; return a })()"]]
["assertScript",["1n",1]]
"####,
    },
    Case {
        name: "the port",
        options: r####"{}"####,
        page: r####"<p></p>"####,
        calls: r####"
["assertPortIs",["PORT"]]
["assertPortIsNot",["PORT"]]
["assertUrlIs",["BASE/p/*"]]
"####,
    },
    Case {
        name: "a link that takes its time",
        options: r####"{}"####,
        page: r####"<h1>First</h1><a href=/slow/300>Slow</a><form action=/other><button type=submit>Send</button></form>"####,
        calls: r####"
["click",["Slow"]]
["url",[]]
["assertSee",["Slow"]]
["navigate",["/p/0"]]
["back",[]]
["back",[]]
["submit",[]]
["assertSee",["Other"]]
["submit",[]]
"####,
    },
    Case {
        name: "nothing to submit",
        options: r####"{}"####,
        page: r####"<button type=submit>A</button><button type=submit>B</button>"####,
        calls: r####"
["submit",[]]
"####,
    },
    Case {
        name: "a page that goes elsewhere while it loads",
        options: r####"{}"####,
        page: r####"<script>location.href='/other'</script>"####,
        calls: r####"
["assertSee",["Other"]]
["url",[]]
"####,
    },
    Case {
        name: "errors and logs",
        options: r####"{}"####,
        page: r####"<script>console.log('noise', 1, {}); setTimeout(() => missing(), 0); Promise.reject(new Error('left')); Promise.reject('text')</script>"####,
        calls: r####"
["wait",[0.05]]
["assertNoConsoleLogs",[]]
["assertNoJavaScriptErrors",[]]
["assertNoSmoke",[]]
["navigate",["/other"]]
["assertNoJavaScriptErrors",[]]
"####,
    },
    Case {
        name: "no errors",
        options: r####"{}"####,
        page: r####"<script>console.info('a'); console.error('b'); try { missing() } catch {}</script><iframe srcdoc="<script>console.log('inside'); missing()</script>"></iframe>"####,
        calls: r####"
["assertNoConsoleLogs",[]]
["assertNoJavaScriptErrors",[]]
["assertNoSmoke",[]]
["script",["console.log('later')"]]
["assertNoConsoleLogs",[]]
"####,
    },
    Case {
        name: "images",
        options: r####"{}"####,
        page: r####"<img src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==">"####,
        calls: r####"
["assertNoBrokenImages",[]]
["assertNoMissingImages",[]]
["script",["new Promise(done => { const image = new Image; image.onerror = done; image.src = '/absent.png'; document.body.append(image) }).then(() => 1)"]]
["assertNoBrokenImages",[]]
["assertNoMissingImages",[]]
"####,
    },
    Case {
        name: "files",
        options: r####"{}"####,
        page: r####"<input type=file id=one name=one><input type=file id=many multiple><label for=one>Pick</label><p id=t>x</p><script>addEventListener('change', async e => { out.textContent = (await Promise.all([...e.target.files].map(async f => `${f.name}/${f.type}/${await f.text()}`))).join() })</script><output id=out></output>"####,
        calls: r####"
["attach",["one","a.txt"]]
["assertSeeIn",["#out","a.txt/text/plain/first"]]
["attach",["#many",["a.txt","b.csv"]]]
["assertSeeIn",["#out","b.csv/text/csv/x,y"]]
["attach",["#one",["a.txt","b.csv"]]]
["attach",["#one","absent.txt"]]
["attach",["#t","a.txt"]]
["locator",[[["locator",["#one"]]],"setInputFiles",["b.csv"]]]
["assertSeeIn",["#out","b.csv/text/csv/x,y"]]
["locator",[[["locator",["#t"]]],"setInputFiles",["b.csv"]]]
"####,
    },
    Case {
        name: "a native drag",
        options: r####"{}"####,
        page: r####"<style>.box{width:80px;height:80px;border:1px solid;margin:5px}</style><div class=box id=a draggable=true>A</div><div class=box id=b>B</div><div class=box id=c>C</div><div class=box id=n>N</div><p id=seen></p><script>const see=t=>seen.textContent+=t+' ';a.addEventListener('dragstart',e=>{see('start');e.dataTransfer.setData('text/plain','data')});a.addEventListener('dragend',()=>see('end'));for(const type of ['dragenter','dragover','drop'])b.addEventListener(type,e=>{e.preventDefault();if(type!='dragover')see(type+':'+e.dataTransfer.getData('text/plain'))});c.addEventListener('drop',()=>see('never'));for(const type of ['mousedown','mouseup'])n.addEventListener(type,()=>see(type));document.addEventListener('mousemove',e=>e.buttons&&see('move'+e.buttons))</script>"####,
        calls: r####"
["drag",["#a","#b"]]
["wait",[0.1]]
["text",["#seen"]]
["drag",["#a","#c"]]
["wait",[0.1]]
["text",["#seen"]]
["drag",["#n","#b"]]
["text",["#seen"]]
["drag",["#a","#absent"]]
["text",["#seen"]]
"####,
    },
    Case {
        name: "a drag with the pointer",
        options: r####"{}"####,
        page: r####"<style>#a{position:absolute;left:0;top:0;width:50px;height:50px;background:red}#b{position:absolute;left:200px;top:200px;width:80px;height:80px;background:blue}</style><div id=b></div><div id=a></div><p id=seen></p><script>let on=null;a.onpointerdown=e=>on=1;document.onpointermove=e=>{if(on){a.style.pointerEvents='none';a.style.left=e.clientX+'px';a.style.top=e.clientY+'px'}};document.onpointerup=e=>{on=null;seen.textContent+=e.target.id+' '}</script>"####,
        calls: r####"
["drag",["#a","#b"]]
["text",["#seen"]]
["script",["a.style.left"]]
["locator",[[["locator",["#a"]]],"dragTo",[[["locator",["#b"]]],{}]]]
"####,
    },
    Case {
        name: "a drag of a locator",
        options: r####"{}"####,
        page: r####"<style>.box{width:80px;height:80px;border:1px solid;margin:5px}</style><div class=box id=a draggable=true>A</div><div class=box id=b>B</div><div class=box id=c>C</div><div class=box id=n>N</div><p id=seen></p><script>const see=t=>seen.textContent+=t+' ';a.addEventListener('dragstart',e=>{see('start');e.dataTransfer.setData('text/plain','data')});a.addEventListener('dragend',()=>see('end'));for(const type of ['dragenter','dragover','drop'])b.addEventListener(type,e=>{e.preventDefault();if(type!='dragover')see(type+':'+e.dataTransfer.getData('text/plain'))});c.addEventListener('drop',()=>see('never'));for(const type of ['mousedown','mouseup'])n.addEventListener(type,()=>see(type));document.addEventListener('mousemove',e=>e.buttons&&see('move'+e.buttons))</script>"####,
        calls: r####"
["locator",[[["locator",["#a"]]],"dragTo",[[["locator",["#b"]]],{}]]]
["wait",[0.1]]
["text",["#seen"]]
["locator",[[["locator",["#absent"]]],"dragTo",[[["locator",["#b"]]],{}]]]
"####,
    },
    Case {
        name: "a drag that the page prevents",
        options: r####"{}"####,
        page: r####"<style>.box{width:80px;height:80px;border:1px solid;margin:5px}</style><div class=box id=a draggable=true>A</div><div class=box id=b>B</div><div class=box id=c>C</div><div class=box id=n>N</div><p id=seen></p><script>const see=t=>seen.textContent+=t+' ';a.addEventListener('dragstart',e=>{see('start');e.dataTransfer.setData('text/plain','data')});a.addEventListener('dragend',()=>see('end'));for(const type of ['dragenter','dragover','drop'])b.addEventListener(type,e=>{e.preventDefault();if(type!='dragover')see(type+':'+e.dataTransfer.getData('text/plain'))});c.addEventListener('drop',()=>see('never'));for(const type of ['mousedown','mouseup'])n.addEventListener(type,()=>see(type));document.addEventListener('mousemove',e=>e.buttons&&see('move'+e.buttons))</script><script>a.addEventListener('dragstart',e=>e.preventDefault())</script>"####,
        calls: r####"
["drag",["#a","#b"]]
["text",["#seen"]]
"####,
    },
    Case {
        name: "locators",
        options: r####"{}"####,
        page: r####"<h1 id=heading>Heading</h1><input id=name name=full_name data-test=name-box data-kind=person><textarea id=notes name=notes></textarea>
<select id=color name=color><option value=r>Red</option><option value=g>Green</option><option value=b disabled>Blue</option></select><select id=many multiple><option>One</option><option>Two</option><option>Three</option></select>
<input type=checkbox name=terms id=terms><input type=checkbox id=partial><script>document.querySelector('#partial').indeterminate=true</script>
<input type=radio name=size value=S><input type=radio name=size value=L><input name=locked id=locked disabled><input id=fixed readonly value=fixed>
<button id=save onclick="out.textContent='saved'">Save</button><button name=named onclick="out.textContent='named'">Text</button><button disabled>Closed</button>
<p onclick="out.textContent='first'">Repeated</p><p onclick="out.textContent='second'">Repeated</p><p id=hidden style=display:none>Hidden text</p>
<section id=copies><span hidden>Multiple</span><span>Multiple</span></section><ul id=list><li>One item</li><li>Two items</li><li>Three</li></ul><a href=/other>Next page</a><output id=out></output><i id=empty></i>"####,
        calls: r####"
["locator",[[["locator",["#name"]]],"fill",["Loc"]]]
["locator",[[["locator",["#name"]]],"inputValue",[]]]
["locator",[[["locator",["#list"]]],"inputValue",[]]]
["locator",[[["locator",["#locked"]]],"fill",["x"]]]
["locator",[[["locator",["li"]],["first",[]]],"innerText",[]]]
["locator",[[["locator",["li"]],["last",[]]],"textContent",[]]]
["locator",[[["locator",["li"]],["nth",[1]]],"innerHTML",[]]]
["locator",[[["locator",["li"]]],"innerText",[]]]
["locator",[[["locator",["li"]]],"textContent",[]]]
["locator",[[["locator",["li"]]],"innerHTML",[]]]
["locator",[[["locator",["li"]]],"count",[]]]
["locator",[[["locator",["li"]]],"allInnerTexts",[]]]
["locator",[[["locator",["li"]]],"allTextContents",[]]]
["locator",[[["locator",["li"]],["filter",[{"hasText":"item"}]]],"count",[]]]
["locator",[[["locator",["span"]],["filter",[{"visible":true}]]],"count",[]]]
["locator",[[["locator",["#list"]],["getByText",["Two items",{"exact":true}]]],"isVisible",[]]]
["locator",[[["locator",["#hidden"]]],"isVisible",[]]]
["locator",[[["locator",["li"]]],"isVisible",[]]]
["locator",[[["locator",["#hidden"]]],"isHidden",[]]]
["locator",[[["locator",["li"]]],"isHidden",[]]]
["locator",[[["locator",["#locked"]]],"isEnabled",[]]]
["locator",[[["locator",["#absent"]]],"isEnabled",[]]]
["locator",[[["locator",["#locked"]]],"isDisabled",[]]]
["locator",[[["locator",["#absent"]]],"isDisabled",[]]]
["locator",[[["locator",["#fixed"]]],"isEditable",[]]]
["locator",[[["locator",["#name"]]],"isEditable",[]]]
["locator",[[["locator",["#list"]]],"isEditable",[]]]
["locator",[[["locator",["#terms"]]],"isChecked",[]]]
["locator",[[["locator",["#name"]]],"isChecked",[]]]
["locator",[[["locator",["#terms"]]],"check",[]]]
["locator",[[["locator",["#name"]]],"check",[]]]
["locator",[[["locator",["#terms"]]],"uncheck",[]]]
["locator",[[["locator",["#name"]]],"uncheck",[]]]
["locator",[[["locator",["#name"]]],"clear",[]]]
["locator",[[["locator",["#fixed"]]],"clear",[]]]
["locator",[[["locator",["#notes"]]],"focus",[]]]
["locator",[[["locator",["#absent"]]],"focus",[]]]
["script",["document.activeElement.id"]]
["locator",[[["locator",["#notes"]]],"type",["ab"]]]
["locator",[[["locator",["#absent"]]],"type",["ab"]]]
["locator",[[["locator",["#notes"]]],"press",["Backspace"]]]
["locator",[[["locator",["#notes"]]],"press",["Nothing"]]]
["value",["notes"]]
["locator",[[["locator",["#color"]]],"selectOption",["Green"]]]
["locator",[[["locator",["#color"]]],"selectOption",["Black"]]]
["locator",[[["locator",["#name"]]],"getAttribute",["data-kind"]]]
["locator",[[["locator",["#name"]]],"getAttribute",["title"]]]
["locator",[[["locator",["#absent"]]],"getAttribute",["title"]]]
["locator",[[["getByRole",["button",{"name":"Save","exact":true}]]],"click",[]]]
["locator",[[["getByRole",["button",{"name":"save"}]]],"click",[{"timeout":200}]]]
["locator",[[["getByRole",["button",{"name":"Closed"}]]],"click",[{"timeout":200}]]]
["locator",[[["getByRole",["button",{"disabled":true}]]],"count",[]]]
["locator",[[["locator",["#save"]]],"dblclick",[]]]
["locator",[[["locator",["#hidden"]]],"dblclick",[]]]
["locator",[[["locator",["#save"]]],"hover",[]]]
["locator",[[["locator",["#hidden"]]],"hover",[]]]
["locator",[[["getByTestId",["absent"]]],"count",[]]]
["locator",[[["getByLabel",["x",{"exact":false}]]],"count",[]]]
["locator",[[["locator",["#list"]]],"scrollIntoViewIfNeeded",[]]]
["locator",[[["locator",["#absent"]]],"scrollIntoViewIfNeeded",[]]]
["locator",[[["locator",["#hidden"]]],"boundingBox",[]]]
["locator",[[["locator",["#heading"]]],"boundingBox",[]]]
["locator",[[["locator",["#absent"]]],"boundingBox",[]]]
"####,
    },
    Case {
        name: "ways to find an element",
        options: r####"{}"####,
        page: r####"<p data-testid=one>Some words</p><p data-testid='with "quotes"'>Other</p><label for=name>Full name</label><input id=name placeholder="Type here"><input aria-label="Full" placeholder="type">
<img alt="A red dot" src="data:,"><a title="More about it" href=/other>Link</a><span title=more>Span</span><ul><li>One item</li><li>Two items</li><li>Three</li></ul>"####,
        calls: r####"
["locator",[[["getByTestId",["one"]]],"count",[]]]
["locator",[[["getByTestId",["ONE"]]],"count",[]]]
["locator",[[["getByTestId",["on"]]],"count",[]]]
["locator",[[["getByTestId",["with \"quotes\""]]],"count",[]]]
["locator",[[["getByLabel",["full"]]],"count",[]]]
["locator",[[["getByLabel",["full",{"exact":true}]]],"count",[]]]
["locator",[[["getByLabel",["Full name",{"exact":true}]]],"count",[]]]
["locator",[[["getByLabel",["full name",{"exact":true}]]],"count",[]]]
["locator",[[["getByLabel",["absent"]]],"count",[]]]
["locator",[[["getByPlaceholder",["type"]]],"count",[]]]
["locator",[[["getByPlaceholder",["type",{"exact":true}]]],"count",[]]]
["locator",[[["getByPlaceholder",["Type here",{"exact":true}]]],"count",[]]]
["locator",[[["getByPlaceholder",["type here",{"exact":true}]]],"count",[]]]
["locator",[[["getByPlaceholder",["absent"]]],"count",[]]]
["locator",[[["getByAltText",["red"]]],"count",[]]]
["locator",[[["getByAltText",["red",{"exact":true}]]],"count",[]]]
["locator",[[["getByAltText",["A red dot",{"exact":true}]]],"count",[]]]
["locator",[[["getByAltText",["a red dot",{"exact":true}]]],"count",[]]]
["locator",[[["getByAltText",["absent"]]],"count",[]]]
["locator",[[["getByTitle",["more"]]],"count",[]]]
["locator",[[["getByTitle",["more",{"exact":true}]]],"count",[]]]
["locator",[[["getByTitle",["More about it",{"exact":true}]]],"count",[]]]
["locator",[[["getByTitle",["more about it",{"exact":true}]]],"count",[]]]
["locator",[[["getByTitle",["absent"]]],"count",[]]]
["locator",[[["getByText",["some"]]],"count",[]]]
["locator",[[["getByText",["some",{"exact":true}]]],"count",[]]]
["locator",[[["getByText",["Some words",{"exact":true}]]],"count",[]]]
["locator",[[["getByText",["some words",{"exact":true}]]],"count",[]]]
["locator",[[["getByText",["absent"]]],"count",[]]]
["locator",[[["locator",["li"]],["filter",[{"hasNotText":"item"}]]],"allInnerTexts",[]]]
["locator",[[["locator",["li"]],["filter",[{"hasNotText":"absent"}]]],"count",[]]]
["locator",[[["locator",["li"]],["filter",[{"hasText":"item","hasNotText":"two"}]]],"allInnerTexts",[]]]
["locator",[[["getByPlaceholder",["Type here"]]],"fill",["x"]]]
["locator",[[["getByLabel",["Full name"]]],"inputValue",[]]]
"####,
    },
    Case {
        name: "a tap",
        options: r####"{"hasTouch":true}"####,
        page: r####"<button id=a>Go</button>"####,
        calls: r####"
["click",["#a"]]
["locator",[[["locator",["#a"]]],"tap",[]]]
"####,
    },
    Case {
        name: "a selection of text",
        options: r####"{}"####,
        page: r####"<p id=a>Text</p>"####,
        calls: r####"
["text",["#a"]]
["locator",[[["locator",["#a"]]],"selectText",[]]]
"####,
    },
    Case {
        name: "pictures",
        options: r####"{}"####,
        page: r####"<div id=a style='width:40px;height:30px;background:red'></div><input autofocus>"####,
        calls: r####"
["screenshot",[]]
["screenshot",[false,"two.png"]]
["screenshot",[true,"../three"]]
["screenshotElement",["#a","four"]]
["screenshotElement",["#absent","five"]]
["locator",[[["locator",["#absent"]]],"screenshot",[]]]
["resize",[400,500]]
["script",["[innerWidth, innerHeight, screen.width, devicePixelRatio]"]]
"####,
    },
    Case {
        name: "a picture of a locator",
        options: r####"{}"####,
        page: r####"<div id=a style='width:40px;height:30px;background:red'></div>"####,
        calls: r####"
["locator",[[["locator",["#a"]]],"screenshot",[]]]
"####,
    },
    Case {
        name: "a picture as JPEG",
        options: r####"{}"####,
        page: r####"<div id=a style='width:40px;height:30px;background:red'></div>"####,
        calls: r####"
["locator",[[["locator",["#a"]]],"screenshot",[{"type":"jpeg","quality":60}]]]
"####,
    },
    Case {
        name: "init scripts",
        options: r####"{}"####,
        page: r####"<p id=p></p><script>p.textContent=String(window.setup)</script>"####,
        calls: r####"
["text",["#p"]]
["addInitScript",["window.setup = 5"]]
["refresh",[]]
["text",["#p"]]
"####,
    },
    Case {
        name: "a desktop",
        options: r####"{}"####,
        page: r####"<meta name=viewport content="width=device-width">"####,
        calls: r####"
["script",["[innerWidth, innerHeight, screen.width, screen.height, devicePixelRatio, navigator.maxTouchPoints, 'ontouchstart' in window, matchMedia('(pointer: coarse)').matches, matchMedia('(hover: none)').matches, matchMedia('(prefers-color-scheme: dark)').matches, matchMedia('(prefers-reduced-motion: reduce)').matches, screen.orientation.type, navigator.language, navigator.languages, Intl.DateTimeFormat().resolvedOptions().timeZone, new Date(0).getHours(), (1.5).toLocaleString(), navigator.userAgent, navigator.webdriver, document.hasFocus()]"]]
["navigate",["/headers"]]
["script",["(all => { if (!all.some(l => /^user-agent:/i.test(l))) throw new Error('no headers'); return all.filter(l => !/^host|^referer/i.test(l)).sort() })(document.querySelector('pre').textContent.split(/\\r?\\n/))"]]
"####,
    },
    Case {
        name: "a phone",
        options: r####"{"viewport":{"width":393,"height":852},"deviceScaleFactor":3,"isMobile":true,"hasTouch":true,"colorScheme":"dark"}"####,
        page: r####"<meta name=viewport content="width=device-width"><p style=width:900px>Wide</p>"####,
        calls: r####"
["script",["[innerWidth, innerHeight, screen.width, screen.height, devicePixelRatio, navigator.maxTouchPoints, 'ontouchstart' in window, matchMedia('(pointer: coarse)').matches, matchMedia('(hover: none)').matches, matchMedia('(prefers-color-scheme: dark)').matches, matchMedia('(prefers-reduced-motion: reduce)').matches, screen.orientation.type, navigator.language, navigator.languages, Intl.DateTimeFormat().resolvedOptions().timeZone, new Date(0).getHours(), (1.5).toLocaleString(), navigator.userAgent, navigator.webdriver, document.hasFocus()]"]]
["resize",[500,300]]
["script",["[innerWidth, innerHeight, screen.width, screen.height, devicePixelRatio, navigator.maxTouchPoints, 'ontouchstart' in window, matchMedia('(pointer: coarse)').matches, matchMedia('(hover: none)').matches, matchMedia('(prefers-color-scheme: dark)').matches, matchMedia('(prefers-reduced-motion: reduce)').matches, screen.orientation.type, navigator.language, navigator.languages, Intl.DateTimeFormat().resolvedOptions().timeZone, new Date(0).getHours(), (1.5).toLocaleString(), navigator.userAgent, navigator.webdriver, document.hasFocus()]"]]
"####,
    },
    Case {
        name: "a phone without a viewport",
        options: r####"{"viewport":{"width":375,"height":812},"deviceScaleFactor":2,"isMobile":true,"hasTouch":true}"####,
        page: r####"<p style=width:900px>Wide</p><button id=b>Go</button>"####,
        calls: r####"
["script",["[innerWidth, innerHeight, screen.width, screen.height, devicePixelRatio, navigator.maxTouchPoints, 'ontouchstart' in window, matchMedia('(pointer: coarse)').matches, matchMedia('(hover: none)').matches, matchMedia('(prefers-color-scheme: dark)').matches, matchMedia('(prefers-reduced-motion: reduce)').matches, screen.orientation.type, navigator.language, navigator.languages, Intl.DateTimeFormat().resolvedOptions().timeZone, new Date(0).getHours(), (1.5).toLocaleString(), navigator.userAgent, navigator.webdriver, document.hasFocus()]"]]
["click",["Go"]]
"####,
    },
    Case {
        name: "a tablet that lies",
        options: r####"{"viewport":{"width":1366,"height":1024},"deviceScaleFactor":2.5,"isMobile":true,"hasTouch":true}"####,
        page: r####"<meta name=viewport content="width=device-width">"####,
        calls: r####"
["script",["[innerWidth, innerHeight, screen.width, screen.height, devicePixelRatio, navigator.maxTouchPoints, 'ontouchstart' in window, matchMedia('(pointer: coarse)').matches, matchMedia('(hover: none)').matches, matchMedia('(prefers-color-scheme: dark)').matches, matchMedia('(prefers-reduced-motion: reduce)').matches, screen.orientation.type, navigator.language, navigator.languages, Intl.DateTimeFormat().resolvedOptions().timeZone, new Date(0).getHours(), (1.5).toLocaleString(), navigator.userAgent, navigator.webdriver, document.hasFocus()]"]]
"####,
    },
    Case {
        name: "another language and time",
        options: r####"{"locale":"es-ES","timezoneId":"America/New_York"}"####,
        page: r####"<p></p>"####,
        calls: r####"
["script",["[innerWidth, innerHeight, screen.width, screen.height, devicePixelRatio, navigator.maxTouchPoints, 'ontouchstart' in window, matchMedia('(pointer: coarse)').matches, matchMedia('(hover: none)').matches, matchMedia('(prefers-color-scheme: dark)').matches, matchMedia('(prefers-reduced-motion: reduce)').matches, screen.orientation.type, navigator.language, navigator.languages, Intl.DateTimeFormat().resolvedOptions().timeZone, new Date(0).getHours(), (1.5).toLocaleString(), navigator.userAgent, navigator.webdriver, document.hasFocus()]"]]
["navigate",["/headers"]]
["script",["(all => { if (!all.some(l => /^user-agent:/i.test(l))) throw new Error('no headers'); return all.filter(l => !/^host|^referer/i.test(l)).sort() })(document.querySelector('pre').textContent.split(/\\r?\\n/))"]]
"####,
    },
    Case {
        name: "another browser",
        options: r####"{"userAgent":"Mozilla/5.0 (Linux; Android 14; Pixel 8) Test/1.0"}"####,
        page: r####"<p></p>"####,
        calls: r####"
["script",["[innerWidth, innerHeight, screen.width, screen.height, devicePixelRatio, navigator.maxTouchPoints, 'ontouchstart' in window, matchMedia('(pointer: coarse)').matches, matchMedia('(hover: none)').matches, matchMedia('(prefers-color-scheme: dark)').matches, matchMedia('(prefers-reduced-motion: reduce)').matches, screen.orientation.type, navigator.language, navigator.languages, Intl.DateTimeFormat().resolvedOptions().timeZone, new Date(0).getHours(), (1.5).toLocaleString(), navigator.userAgent, navigator.webdriver, document.hasFocus()]"]]
["script",["navigator.userAgentData ? [navigator.userAgentData.mobile, navigator.userAgentData.platform, navigator.userAgentData.brands] : null"]]
["navigate",["/headers"]]
["script",["(all => { if (!all.some(l => /^user-agent:/i.test(l))) throw new Error('no headers'); return all.filter(l => !/^host|^referer/i.test(l)).sort() })(document.querySelector('pre').textContent.split(/\\r?\\n/))"]]
"####,
    },
    Case {
        name: "a time zone that is none",
        options: r####"{"timezoneId":"Nowhere/None"}"####,
        page: r####"<p></p>"####,
        calls: r####"
["assertSee",["x"]]
"####,
    },
    Case {
        name: "a place",
        options: r####"{"geolocation":{"latitude":41.4,"longitude":2.2},"permissions":["geolocation"]}"####,
        page: r####"<p></p>"####,
        calls: r####"
["script",["new Promise(done => navigator.geolocation.getCurrentPosition(p => done([p.coords.latitude, p.coords.longitude, p.coords.accuracy]), e => done(e.code)))"]]
["script",["navigator.permissions.query({name: 'geolocation'}).then(p => p.state)"]]
"####,
    },
    Case {
        name: "no place",
        options: r####"{}"####,
        page: r####"<p></p>"####,
        calls: r####"
["script",["navigator.permissions.query({name: 'geolocation'}).then(p => p.state)"]]
"####,
    },
    Case {
        name: "an option that is not here",
        options: r####"{"ignoreHTTPSErrors":true}"####,
        page: r####"<p></p>"####,
        calls: r####"
["title",[]]
"####,
    },
    Case {
        name: "dialogs",
        options: r####"{}"####,
        page: r####"<button onclick="out.textContent=[alert('a'),confirm('b'),prompt('c','d')].join('|')">Ask</button><output id=out></output><script>onbeforeunload=e=>{e.preventDefault()}</script>"####,
        calls: r####"
["click",["Ask"]]
["text",["#out"]]
["script",["confirm('x')"]]
["navigate",["/other"]]
["assertSee",["Other"]]
"####,
    },
    Case {
        name: "another tab",
        options: r####"{}"####,
        page: r####"<a href=/other target=_blank>Open</a><button onclick="window.other=open('/other');out.textContent=!!other">Script</button><output id=out></output>"####,
        calls: r####"
["click",["Open"]]
["url",[]]
["click",["Script"]]
["text",["#out"]]
["waitForFunction",["window.other.document.querySelector('h1')?.textContent === 'Other'"]]
["assertSee",["Open"]]
"####,
    },
    Case {
        name: "policy: scripts",
        options: r####"{}"####,
        page: r####"<p>Text</p>"####,
        calls: r####"
["assertSee",["Text"]]
["script",["1 + 1"]]
["assertScript",["document.title","Case"]]
["waitForFunction",["true"]]
["title",[]]
["assertNoConsoleLogs",[]]
"####,
    },
    Case {
        name: "policy: accessibility",
        options: r####"{}"####,
        page: r####"<html lang=en><h1>Text</h1>"####,
        calls: r####"
["assertNoAccessibilityIssues",[]]
"####,
    },
    Case {
        name: "accessibility",
        options: r####"{}"####,
        page: r####"<main><h1>Text</h1><button id=b></button><img src='data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw=='></main>"####,
        calls: r####"
["assertNoAccessibilityIssues",[]]
["assertNoAccessibilityIssues",[0]]
["assertNoAccessibilityIssues",[3]]
["assertNoAccessibilityIssues",[4]]
["script",["document.documentElement.lang='en'; b.textContent='Go'; document.querySelector('img').alt='A'; 1"]]
["assertNoAccessibilityIssues",[]]
["assertNoAccessibilityIssues",[3]]
"####,
    },
    Case {
        name: "accessibility in a frame",
        options: r####"{}"####,
        page: r####"<main><h1>Text</h1><iframe title=f srcdoc="<html lang=en><title>t</title><main><button></button></main>"></iframe></main><script>document.documentElement.lang='en'</script>"####,
        calls: r####"
["assertNoAccessibilityIssues",[]]
"####,
    },
    Case {
        name: "a quiet network",
        options: r####"{}"####,
        page: r####"<p id=p>0</p><script>(async()=>{for(let i=0;i<4;i++){await (await fetch('/slow/100')).text();p.textContent=i+1}})()</script>"####,
        calls: r####"
["waitForEvent",["networkidle"]]
["waitForEvent",["networkidle"]]
["text",["#p"]]
"####,
    },
    Case {
        name: "a quiet network with a frame",
        options: r####"{}"####,
        page: r####"<iframe src=/slow/300></iframe><iframe></iframe><iframe loading=lazy style=margin-top:9000px src=/other></iframe><script>addEventListener('load',()=>document.body.append(document.createElement('iframe')))</script>"####,
        calls: r####"
["waitForEvent",["networkidle"]]
["waitForEvent",["networkidle"]]
["script",["frames[0].document.querySelector('h1').textContent"]]
"####,
    },
    Case {
        name: "a quiet network after a page with a frame of another site",
        options: r####"{}"####,
        page: r####"<script>const far=document.createElement('iframe'); far.src=location.href.replace('127.0.0.1','localhost').replace(location.pathname,'/other'); document.body.append(far)</script>"####,
        calls: r####"
["navigate",["/other",{"waitUntil":"networkidle"}]]
["assertSee",["Other"]]
"####,
    },
    Case {
        name: "selectors of Playwright",
        options: r####"{}"####,
        page: r####"<h1 id=heading>Heading</h1><input id=name name=full_name data-test=name-box data-kind=person><textarea id=notes name=notes></textarea>
<select id=color name=color><option value=r>Red</option><option value=g>Green</option><option value=b disabled>Blue</option></select><select id=many multiple><option>One</option><option>Two</option><option>Three</option></select>
<input type=checkbox name=terms id=terms><input type=checkbox id=partial><script>document.querySelector('#partial').indeterminate=true</script>
<input type=radio name=size value=S><input type=radio name=size value=L><input name=locked id=locked disabled><input id=fixed readonly value=fixed>
<button id=save onclick="out.textContent='saved'">Save</button><button name=named onclick="out.textContent='named'">Text</button><button disabled>Closed</button>
<p onclick="out.textContent='first'">Repeated</p><p onclick="out.textContent='second'">Repeated</p><p id=hidden style=display:none>Hidden text</p>
<section id=copies><span hidden>Multiple</span><span>Multiple</span></section><ul id=list><li>One item</li><li>Two items</li><li>Three</li></ul><a href=/other>Next page</a><output id=out></output><i id=empty></i>"####,
        calls: r####"
["click",["button:has-text(\"Save\")"]]
["assertSeeIn",["#out","saved"]]
["assertVisible",["ul:has(li:text-is(\"Three\"))"]]
["assertVisible",["ul:has(li:text-is(\"Four\"))"]]
["click",["internal:role=button[name=\"Save\"i]"]]
["assertCount",["li:nth-child(2)",1]]
["assertCount",["text=item",2]]
["assertVisible",["xpath=//ul"]]
["click",["#list >> text=Three"]]
"####,
    },
    Case {
        name: "a selector that is wrong",
        options: r####"{}"####,
        page: r####"<h1 id=heading>Heading</h1><input id=name name=full_name data-test=name-box data-kind=person><textarea id=notes name=notes></textarea>
<select id=color name=color><option value=r>Red</option><option value=g>Green</option><option value=b disabled>Blue</option></select><select id=many multiple><option>One</option><option>Two</option><option>Three</option></select>
<input type=checkbox name=terms id=terms><input type=checkbox id=partial><script>document.querySelector('#partial').indeterminate=true</script>
<input type=radio name=size value=S><input type=radio name=size value=L><input name=locked id=locked disabled><input id=fixed readonly value=fixed>
<button id=save onclick="out.textContent='saved'">Save</button><button name=named onclick="out.textContent='named'">Text</button><button disabled>Closed</button>
<p onclick="out.textContent='first'">Repeated</p><p onclick="out.textContent='second'">Repeated</p><p id=hidden style=display:none>Hidden text</p>
<section id=copies><span hidden>Multiple</span><span>Multiple</span></section><ul id=list><li>One item</li><li>Two items</li><li>Three</li></ul><a href=/other>Next page</a><output id=out></output><i id=empty></i>"####,
        calls: r####"
["click",["li["]]
"####,
    },
    Case {
        name: "a selector by its place",
        options: r####"{}"####,
        page: r####"<h1 id=heading>Heading</h1><input id=name name=full_name data-test=name-box data-kind=person><textarea id=notes name=notes></textarea>
<select id=color name=color><option value=r>Red</option><option value=g>Green</option><option value=b disabled>Blue</option></select><select id=many multiple><option>One</option><option>Two</option><option>Three</option></select>
<input type=checkbox name=terms id=terms><input type=checkbox id=partial><script>document.querySelector('#partial').indeterminate=true</script>
<input type=radio name=size value=S><input type=radio name=size value=L><input name=locked id=locked disabled><input id=fixed readonly value=fixed>
<button id=save onclick="out.textContent='saved'">Save</button><button name=named onclick="out.textContent='named'">Text</button><button disabled>Closed</button>
<p onclick="out.textContent='first'">Repeated</p><p onclick="out.textContent='second'">Repeated</p><p id=hidden style=display:none>Hidden text</p>
<section id=copies><span hidden>Multiple</span><span>Multiple</span></section><ul id=list><li>One item</li><li>Two items</li><li>Three</li></ul><a href=/other>Next page</a><output id=out></output><i id=empty></i>"####,
        calls: r####"
["assertVisible",["li:near(#out)"]]
"####,
    },
    Case {
        name: "a selector that enters a frame",
        options: r####"{}"####,
        page: r####"<iframe id=f src=/other></iframe>"####,
        calls: r####"
["assertSeeIn",["#f >> internal:control=enter-frame >> body","Other"]]
"####,
    },
    Case {
        name: "a name with quotes",
        options: r####"{}"####,
        page: r####"<h1 id=heading>Heading</h1><input id=name name=full_name data-test=name-box data-kind=person><textarea id=notes name=notes></textarea>
<select id=color name=color><option value=r>Red</option><option value=g>Green</option><option value=b disabled>Blue</option></select><select id=many multiple><option>One</option><option>Two</option><option>Three</option></select>
<input type=checkbox name=terms id=terms><input type=checkbox id=partial><script>document.querySelector('#partial').indeterminate=true</script>
<input type=radio name=size value=S><input type=radio name=size value=L><input name=locked id=locked disabled><input id=fixed readonly value=fixed>
<button id=save onclick="out.textContent='saved'">Save</button><button name=named onclick="out.textContent='named'">Text</button><button disabled>Closed</button>
<p onclick="out.textContent='first'">Repeated</p><p onclick="out.textContent='second'">Repeated</p><p id=hidden style=display:none>Hidden text</p>
<section id=copies><span hidden>Multiple</span><span>Multiple</span></section><ul id=list><li>One item</li><li>Two items</li><li>Three</li></ul><a href=/other>Next page</a><output id=out></output><i id=empty></i>"####,
        calls: r####"
["click",["say \"hi\""]]
"####,
    },
    Case {
        name: "a frame",
        options: r####"{}"####,
        page: r####"<iframe id=f src=/other></iframe>"####,
        calls: r####"
["frame",["#f"]]
"####,
    },
    Case {
        name: "a script on all matches",
        options: r####"{}"####,
        page: r####"<h1 id=heading>Heading</h1><input id=name name=full_name data-test=name-box data-kind=person><textarea id=notes name=notes></textarea>
<select id=color name=color><option value=r>Red</option><option value=g>Green</option><option value=b disabled>Blue</option></select><select id=many multiple><option>One</option><option>Two</option><option>Three</option></select>
<input type=checkbox name=terms id=terms><input type=checkbox id=partial><script>document.querySelector('#partial').indeterminate=true</script>
<input type=radio name=size value=S><input type=radio name=size value=L><input name=locked id=locked disabled><input id=fixed readonly value=fixed>
<button id=save onclick="out.textContent='saved'">Save</button><button name=named onclick="out.textContent='named'">Text</button><button disabled>Closed</button>
<p onclick="out.textContent='first'">Repeated</p><p onclick="out.textContent='second'">Repeated</p><p id=hidden style=display:none>Hidden text</p>
<section id=copies><span hidden>Multiple</span><span>Multiple</span></section><ul id=list><li>One item</li><li>Two items</li><li>Three</li></ul><a href=/other>Next page</a><output id=out></output><i id=empty></i>"####,
        calls: r####"
["locator",[[["locator",["li"]]],"evaluateAll",["items => items.length"]]]
"####,
    },
    Case {
        name: "a date",
        options: r####"{}"####,
        page: r####"<input type=date id=d><input type=time id=t><input type=number id=n><input type=color id=c><input type=range id=r>"####,
        calls: r####"
["fill",["#d","2026-12-27"]]
["value",["#d"]]
["fill",["#t","10:30"]]
["value",["#t"]]
["fill",["#n","12"]]
["value",["#n"]]
["fill",["#n","x"]]
["fill",["#c","#ff0000"]]
["value",["#c"]]
["fill",["#r","30"]]
["value",["#r"]]
"####,
    },
    Case {
        name: "a date that is none",
        options: r####"{}"####,
        page: r####"<input type=date id=d>"####,
        calls: r####"
["fill",["#d","soon"]]
"####,
    },
    Case {
        name: "files for a text field",
        options: r####"{}"####,
        page: r####"<input id=a>"####,
        calls: r####"
["attach",["#a","a.txt"]]
"####,
    },
    Case {
        name: "a cover",
        options: r####"{}"####,
        page: r####"<button id=b>Go</button><div id=cover style='position:fixed;inset:0'></div>"####,
        calls: r####"
["click",["#b"]]
["hover",["#b"]]
["drag",["#b","#cover"]]
["script",["setTimeout(()=>cover.remove(),200); 1"]]
["click",["#b"]]
"####,
    },
    Case {
        name: "a page that changes its functions",
        options: r####"{}"####,
        page: r####"<p id=a>Text</p><script>Object.keys=()=>[];Array.from=()=>[];document.querySelectorAll=()=>[];JSON.stringify=()=>'no';Element.prototype.getBoundingClientRect=()=>({width:0,height:0,x:0,y:0})</script>"####,
        calls: r####"
["assertSee",["Text"]]
["assertCount",["#a",1]]
["title",[]]
["script",["1"]]
["assertVisible",["#a"]]
["assertNoConsoleLogs",[]]
"####,
    },
    Case {
        name: "shadow roots",
        options: r####"{}"####,
        page: r####"<div id=host></div><script>host.attachShadow({mode:'open'}).innerHTML='<p id=in>Inside</p><input name=deep><button>Deep</button>'</script>"####,
        calls: r####"
["assertSee",["Inside"]]
["fill",["deep","x"]]
["value",["deep"]]
["click",["Deep"]]
["assertFocused",["deep"]]
["click",["#host >> input"]]
["assertFocused",["deep"]]
"####,
    },
];
