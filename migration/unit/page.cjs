'use strict'
// One browser context for one visit(). Pest Browser decides how an element is found, which calls are
// repeated until they hold and what each check compares; this follows it method by method.
// With the path of a socket, this process serves there every page of a test process.
const { chromium } = require('playwright')
const { createServer } = require('node:net')
const { createInterface } = require('node:readline')
const { Script } = require('node:vm')
const fs = require('node:fs')
const path = require('node:path')

// For what a browser that stopped answering would hold for ever.
const LIMIT = 10_000
const within = (promise, limit = LIMIT) => {
    let timer
    const late = new Promise((_, reject) => { timer = setTimeout(() => reject(new Error('The browser does not answer')), limit) })
    return Promise.race([promise, late]).finally(() => clearTimeout(timer))
}

class Failed extends Error {}
// What no repetition mends.
class Refused extends Error {}
const check = (holds, message) => { if (!holds) throw new Failed(message) }
const show = value => JSON.stringify(value) ?? String(value)
const quoted = text => '"' + text.replaceAll('\\', '\\\\').replaceAll('"', '\\"') + '"'

const explicit = selector => /^(?:[#.[]|internal:)/.test(selector) ||
    (!selector.endsWith('[]') && (/[[\]#>+~:*|^,=()]/.test(selector) || /\.[a-zA-Z_-]/.test(selector)))

// Before Playwright 1.51 filter() silently ignores the visible option.
function supportsVisibilityFilter() {
    try {
        const [major, minor] = require('playwright/package.json').version.split('.').map(Number)
        return major === 1 && minor >= 51
    } catch { return false }
}
const canFilter = supportsVisibilityFilter()

// Playwright queryCount can turn a destroyed execution context into zero.
// Let a lost read throw so perform retries the assertion on the next document.
const size = locator => locator.evaluateAll(elements => elements.length)

// `*` stands for anything, as in Pest, and the rest is literal.
const pattern = text => new RegExp('^' + text.replace(/[.*+?^${}()|[\]\\]/g, c => c === '*' ? '[^\\n]*' : '\\' + c) + '\\n?$', 'u')

// Playwright calls a string that is a function and evaluates any other. Only its syntax tells here:
// nothing of it runs outside the page.
function callable(source) {
    try {
        new Script('(' + source + '\n)')
    } catch {
        return source
    }
    return `(() => { const value = (${source}\n); return typeof value === 'function' ? value() : value })()`
}

// The keys that PHP's parse_str() gives, with the last value of each. A bracketed one is a list.
function query(url) {
    const found = new Map()
    for (const [raw, value] of new URL(url).searchParams) {
        const name = raw.replace(/^ +/, '').split('\0', 1)[0]
        const bracket = name.indexOf('[')
        const nested = bracket > 0 && name.includes(']', bracket + 1)
        const key = (nested ? name.slice(0, bracket) : name).replace(/[ .[]/g, '_')
        if (!key) continue
        if (nested) found.set(key, [...(Array.isArray(found.get(key)) ? found.get(key) : []), value])
        else found.set(key, value)
    }
    return found
}

// Repeating these would act twice on the page. Pest lets Playwright wait for the element instead.
const ONCE = new Set(['typeSlowly', 'click', 'rightClick', 'press', 'pressAndWaitFor', 'keys', 'drag', 'append', 'submit', 'navigate',
    'refresh', 'back', 'forward', 'assertNoAccessibilityIssues', 'keyDown', 'keyUp', 'frame', 'locator', 'wait', 'addInitScript', 'evaluate',
    'waitForFunction', 'waitForURL', 'waitForSelector', 'title'])

// input, output: the commands of one page and their answers. place: the directory and the variables of its
// PHP process. browsers: where its browser comes from and goes to.
async function run(input, output, place, browsers) {
    let browser, context, page, timeout = 5000, now = 5000
    const frames = [], reports = []

    async function open(url, options, settings) {
        browser = await browsers.take()
        context = await browser.newContext({
            locale: 'en-US', timezoneId: 'UTC', colorScheme: settings.colorScheme ?? 'light', viewport: {width: 1728, height: 1117},
            deviceScaleFactor: 2, isMobile: false, hasTouch: false, ...(settings.userAgent ? {userAgent: settings.userAgent} : {}), ...options,
        })
        await context.exposeBinding('__laravelTestingReport', (source, entry) => { reports.push({frame: source.frame, ...entry}) })
        await context.addInitScript(() => {
            const report = entry => { try { window.__laravelTestingReport(entry) } catch {} }
            // Where Pest had them before 5.3, and a test of the project can read or take out one.
            window.__pestBrowser = {jsErrors: [], consoleLogs: []}
            const log = console.log
            console.log = (...args) => {
                const message = args.map(String).join(' ')
                report({kind: 'log', message})
                window.__pestBrowser.consoleLogs.push({timestamp: Date.now(), message})
                log.apply(console, args)
            }
            window.addEventListener('error', ({message, filename, lineno, colno}) => {
                report({kind: 'error', message})
                window.__pestBrowser.jsErrors.push({message, filename, lineno, colno})
            })
            window.addEventListener('unhandledrejection', event =>
                report({kind: 'error', message: event.reason instanceof Error ? event.reason.message : String(event.reason)}))
        })
        page = await context.newPage()
        frames.push(page.mainFrame())
        await go(url, {})
    }

    async function go(address, options) {
        const url = new URL(address, place.env.UNIT_BROWSER_URL || undefined)
        if (!['http:', 'https:'].includes(url.protocol)) throw new Refused('Expected HTTP test frontend')
        await page.goto(url.href, {waitUntil: 'load', timeout: now, ...options})
    }

    async function command(root, method, args) {
        const [a, b, c] = args
        const limit = {timeout: now}
        const evaluate = async source => {
            const left = now
            let timer
            const late = new Promise((_, reject) => { timer = setTimeout(() => reject(new Failed(`Timeout ${left}ms exceeded.`)), left) })
            const result = root.evaluate(callable(source))
            result.catch(() => {}) // when it ends after the deadline
            return Promise.race([result, late]).finally(() => clearTimeout(timer))
        }
        // An explicit selector must match one element. A name, an id or a text takes the first.
        const find = async (selector, value = null) => {
            const having = value === null ? '' : `[value=${quoted(String(value))}]`
            if (explicit(selector)) return root.locator(selector + having)
            if (selector.startsWith('@')) {
                const id = quoted(selector.replaceAll('@', ''))
                return any(root.locator(`[data-testid=${id}]${having}, [data-test=${id}]${having}`))
            }
            for (const name of ['id', 'name']) {
                const locator = root.locator(`[${name}="${selector}"]${having}`)
                if (await size(locator) > 0) return any(locator)
            }
            check(value === null, `Selector [${selector}] does not match any element.`)
            return any(root.getByText(selector, {exact: true}))
        }
        // The first match for what acts on one element, and all of them to count.
        const any = locator => Object.assign(locator.first(), {every: locator})
        const every = locator => locator.every ?? locator
        const count = async locator => Math.min(100, await size(every(locator)))
        // Presence alone is independent of which match wins. Keep find's selector
        // parsing for CSS, test ids and strings with special characters.
        const present = async selector => {
            if (typeof selector === 'string' && /^[a-zA-Z0-9 _-]+$/.test(selector)) {
                const fields = root.locator(`[id="${selector}"], [name="${selector}"]`)
                if (fields.or) return await size(fields.or(root.getByText(selector, {exact: true}))) > 0
            }
            return await count(await find(selector)) > 0
        }
        const visible = async (locator, selector = '') => {
            // Pest Locator::all sees only its first 100 matches, including hidden ones.
            // isVisible checks the enclosing frame too, including a frame
            // entered by the selector while root is still the main frame.
            const total = await size(locator)
            if (canFilter && root === frames[0] && !selector.includes('internal:control=') && total > 1 && total <= 100) {
                return await size(locator.filter({visible: true})) > 0
            }
            for (let i = 0; i < Math.min(total, 100); i++) if (await locator.nth(i).isVisible()) return true
            return false
        }
        const at = part => new URL(root.url())[part]
        const input = async selector => (await find(selector)).inputValue(limit)
        const attribute = async (selector, name) => (await find(selector)).getAttribute(name, limit)
        const reported = kind => reports.filter(entry => entry.kind === kind && entry.frame === root).map(entry => entry.message)
        const said = async kind => {
            await evaluate('undefined')
            return reported(kind)
        }
        const target = root === frames[0] ? page : root

        switch (method) {
            case 'navigate': return go(a, b ?? {})
            case 'refresh': await page.reload({waitUntil: 'load', ...limit}); return
            case 'back': await page.goBack(limit); return
            case 'forward': await page.goForward(limit); return
            case 'addInitScript': return context.addInitScript({content: a})
            case 'resize': return page.setViewportSize({width: a, height: b})
            case 'wait':
                if (a == null) throw new Refused('wait() without seconds needs a person')
                return new Promise(done => setTimeout(done, a * 1000))
            case 'waitForEvent': return target.waitForLoadState(a, limit)
            case 'waitForLoadState': return target.waitForLoadState(a ?? 'load', limit)
            case 'waitForFunction': await target.waitForFunction(callable(a), b ?? null, limit); return
            case 'waitForURL': return target.waitForURL(a, limit)
            case 'waitForSelector': await target.waitForSelector(a, {...limit, ...b}); return
            case 'url': return root.url()
            case 'title': return target.title()
            case 'content': return target.content()
            case 'script':
            case 'evaluate': return evaluate(a)
            case 'keyDown': return page.keyboard.down(a)
            case 'keyUp': return page.keyboard.up(a)
            case 'frame': {
                await page.waitForLoadState('networkidle', limit)
                const element = await root.waitForSelector(a, {state: 'attached', ...limit})
                const frame = await element.contentFrame()
                check(frame, `Expected to find iframe [${a}]`)
                frames.push(frame)
                return frames.length - 1
            }
            case 'locator': return locate(root, a, b, c, limit)

            case 'click':
            case 'press': return (await find(a)).click({...limit, ...b})
            case 'pressAndWaitFor':
                await (await find(a)).click(limit)
                return new Promise(done => setTimeout(done, (b ?? 1) * 1000))
            case 'rightClick': return (await find(a)).click({button: 'right', ...limit})
            case 'submit': return (await find('[type="submit"]')).click(limit)
            case 'hover': return (await find(a)).hover(limit)
            case 'type':
            case 'fill': return (await find(a)).fill(String(b), limit)
            case 'typeSlowly': {
                const delay = c ?? 100
                return (await find(a)).pressSequentially(String(b), {delay, timeout: now + delay * [...String(b)].length})
            }
            case 'append': {
                const field = await find(a)
                return field.fill(await field.inputValue(limit) + b, limit)
            }
            case 'clear': return (await find(a)).clear(limit)
            case 'keys':
                for (const key of [b].flat()) await (await find(a)).press(key, limit)
                return
            case 'select': await (await find(a)).selectOption([b].flat().map(String), limit); return
            case 'radio': return (await find(a, b)).click(limit)
            case 'check': return (await find(a, b)).check(limit)
            case 'uncheck': return (await find(a, b)).uncheck(limit)
            case 'attach': return (await find(a)).setInputFiles(files(b), limit)
            case 'drag': return (await find(a)).dragTo(await find(b), limit)
            case 'text': return (await find(a)).textContent(limit)
            case 'value': return input(a)
            case 'attribute': return attribute(a, b)
            case 'screenshot': return capture(b, file => page.screenshot({fullPage: a ?? true, animations: 'disabled', caret: 'hide', scale: 'css', path: file}))
            case 'screenshotElement': return capture(b, file => root.locator(a).screenshot({path: file, ...limit}))

            case 'assertPathIs': return check(pattern(a).test(at('pathname')), `Actual path [${at('pathname')}] does not equal expected path [${a}].`)
            case 'assertPathIsNot': return check(at('pathname') !== a, `Path [${a}] should not equal the actual value.`)
            case 'assertPathBeginsWith': return check(a !== '' && at('pathname').startsWith(a), `Actual path [${at('pathname')}] does not begin with [${a}].`)
            case 'assertPathEndsWith': return check(a !== '' && at('pathname').endsWith(a), `Actual path [${at('pathname')}] does not end with [${a}].`)
            case 'assertPathContains': return check(at('pathname').includes(a), `Actual path [${at('pathname')}] does not contain [${a}].`)
            case 'assertUrlIs': {
                const actual = a.startsWith('/') ? at('pathname') : (at('origin') + at('pathname')).replace(/\/+$/, '')
                return check(pattern(a).test(actual), `Actual URL [${actual}] does not equal expected URL [${a}].`)
            }
            case 'assertSchemeIs': return check(pattern(a).test(at('protocol').slice(0, -1)), `Unexpected scheme [${at('protocol')}].`)
            case 'assertSchemeIsNot': return check(at('protocol').slice(0, -1) !== a, `Unexpected scheme [${a}].`)
            case 'assertHostIs': return check(pattern(a).test(at('hostname')), `Actual host [${at('hostname')}] does not equal expected host [${a}].`)
            case 'assertHostIsNot': return check(at('hostname') !== a, `Unexpected host [${a}].`)
            case 'assertPortIs': return check(pattern(a).test(at('port') || '80'), `Actual port [${at('port')}] does not equal expected port [${a}].`)
            case 'assertPortIsNot': return check((at('port') || '80') !== a, `Unexpected port [${a}].`)
            case 'assertFragmentIs': return check(pattern(a).test(at('hash').slice(1)), `Actual fragment [${at('hash')}] does not equal expected fragment [${a}].`)
            case 'assertFragmentBeginsWith': return check(a !== '' && at('hash').slice(1).startsWith(a), `Actual fragment [${at('hash')}] does not begin with [${a}].`)
            case 'assertFragmentIsNot': return check(at('hash').slice(1) !== a, `Unexpected fragment [${a}].`)
            case 'assertQueryStringHas': {
                const found = query(root.url()).get(a)
                check(found !== undefined, `Did not see expected query string parameter [${a}] in [${root.url()}].`)
                return check(b == null || found === b, `Query string parameter [${a}] had value [${found}], but expected [${b}].`)
            }
            case 'assertQueryStringMissing': return check(!query(root.url()).has(a), `Found unexpected query string parameter [${a}] in [${root.url()}].`)

            case 'assertTitle': { const title = await target.title(); return check(title === String(a), `Expected page title to be [${a}] but found [${title}].`) }
            case 'assertTitleContains': { const title = await target.title(); return check(title.includes(String(a)), `Expected page title to contain [${a}] but found [${title}].`) }
            case 'assertSee':
            case 'waitForText': return check(await visible(root.getByText(String(a))), `Expected to see text [${a}], but it was not found or not visible.`)
            case 'assertDontSee': return check(!await visible(root.getByText(String(a))), `Expected not to see text [${a}], but it was found.`)
            case 'assertSeeIn': return check(await visible(every(await find(a)).getByText(String(b)), a), `Expected to see text [${b}] within element [${a}], but it was not found or not visible.`)
            case 'assertDontSeeIn': return check(await size(every(await find(a)).getByText(String(b))) === 0, `Expected not to see text [${b}] within element [${a}], but it was found.`)
            case 'assertSeeAnythingIn': return check(!['', '0'].includes(await (await find(a)).textContent(limit)), `Expected element [${a}] to contain some text, but it was empty.`)
            case 'assertSeeNothingIn': { const text = await (await find(a)).textContent(limit); return check(['', '0'].includes(text), `Expected element [${a}] to be empty, but it contained [${text}].`) }
            case 'assertCount': { const total = await count(await find(a)); return check(total === b, `Expected to find ${b} elements matching [${a}], but found ${total}.`) }
            case 'assertPresent': return check(await present(a), `Expected element [${a}] to be present in the DOM, but it was not found.`)
            case 'assertNotPresent': return check(!await present(a), `Expected element [${a}] not to be present in the DOM, but it was found.`)
            case 'assertVisible': return check(await (await find(a)).isVisible(), `Expected element [${a}] to be visible, but it was not.`)
            case 'assertMissing': return check(!await (await find(a)).isVisible(), `Expected element [${a}] not to be visible, but it was.`)
            case 'assertSeeLink': return check(await (await find(a)).isVisible(), `Expected to see link [${a}], but it was not found or not visible.`)
            case 'assertDontSeeLink': return check(!await present(a), `Expected not to see link [${a}], but it was found.`)
            case 'assertEnabled':
            case 'assertButtonEnabled': return check(await (await find(a)).isEnabled(limit), `Expected [${a}] to be enabled, but it was disabled.`)
            case 'assertDisabled':
            case 'assertButtonDisabled': return check(await (await find(a)).isDisabled(limit), `Expected [${a}] to be disabled, but it was enabled.`)
            case 'assertFocused':
            case 'assertNotFocused': {
                const focused = await every(await find(a)).evaluateAll(elements => elements.some(element => element.getRootNode().activeElement === element))
                return check(focused === (method === 'assertFocused'), `Expected element [${a}] ${focused ? 'not ' : ''}to be focused.`)
            }
            case 'assertChecked':
            case 'assertRadioSelected': return check(await (await find(a, b)).isChecked(limit), `Expected [${a}] to be checked, but it was not.`)
            case 'assertNotChecked': return check(!await (await find(a, b)).isChecked(limit), `Expected [${a}] not to be checked, but it was.`)
            case 'assertRadioNotSelected': {
                if (b != null) return check(!await (await find(a, b)).isChecked(limit), `Expected [${a}] not to be selected, but it was.`)
                const radios = every(await find(a))
                const total = await count(radios)
                for (let i = 0; i < total; i++) check(!await radios.nth(i).isChecked(limit), `Expected no radio button of [${a}] to be selected.`)
                return
            }
            case 'assertIndeterminate': {
                const box = await find(a, b)
                check(!await box.isChecked(limit), `Expected [${a}] not to be checked, but it was.`)
                return check(await box.evaluate(element => element.indeterminate === true), `Expected [${a}] to be indeterminate, but it was not.`)
            }
            case 'assertSelected':
            case 'assertValue': { const value = await input(a); return check(value === String(b), `Expected [${a}] to have value [${b}], but found [${value}].`) }
            case 'assertNotSelected':
            case 'assertValueIsNot': return check(await input(a) !== String(b), `Expected [${a}] not to have value [${b}], but it did.`)
            case 'assertAriaAttribute':
            case 'assertDataAttribute':
            case 'assertAttribute': {
                const name = {assertAriaAttribute: 'aria-', assertDataAttribute: 'data-'}[method] ?? ''
                const value = await attribute(a, name + b)
                return check(value === String(c), `Expected element [${a}] to have attribute [${name + b}] with value [${c}], but found [${value}].`)
            }
            case 'assertAttributeMissing': { const value = await attribute(a, b); return check(value === null, `Expected element [${a}] not to have attribute [${b}], but it had value [${value}].`) }
            case 'assertAttributeContains': { const value = await attribute(a, b); return check(value !== null && value.includes(String(c)), `Expected attribute [${b}] of element [${a}] to contain [${c}], but found [${value}].`) }
            case 'assertAttributeDoesntContain': { const value = await attribute(a, b); return check(value === null || !value.includes(String(c)), `Expected attribute [${b}] of element [${a}] not to contain [${c}].`) }
            case 'assertSourceHas': return check((await target.content()).includes(a), `Expected page source to contain [${a}], but it was not found.`)
            case 'assertSourceMissing': return check(!(await target.content()).includes(a), `Expected page source not to contain [${a}], but it was found.`)
            case 'assertSourceInHas': return check((await (await find(a)).innerHTML(limit)).includes(b), `Expected the source of [${a}] to contain [${b}], but it was not found.`)
            case 'assertSourceInMissing': return check(!(await (await find(a)).innerHTML(limit)).includes(b), `Expected the source of [${a}] not to contain [${b}], but it was found.`)
            case 'assertScript': {
                const compares = ['==', '!=', '>', '<', '&&', '||'].some(operator => a.includes(operator))
                const source = compares || a.startsWith('return ') || a.startsWith('function') ? a : `function() { return ${a}; }`
                const value = await evaluate(source) ?? null
                return check(same(value, b), `Expected JavaScript expression [${a}] to evaluate to ${show(b)}, but got ${show(value)}.`)
            }
            case 'assertNoJavaScriptErrors': { const found = await said('error'); return check(!found.length, `Expected no JavaScript errors, but found ${found.length}: ${found.join(', ')}`) }
            case 'assertNoConsoleLogs': { const found = await said('log'); return check(!found.length, `Expected no console logs, but found ${found.length}: ${found.join(', ')}`) }
            case 'assertNoSmoke': { const found = [...await said('log'), ...await said('error')]; return check(!found.length, `Expected no console logs or JavaScript errors, but found ${found.length}: ${found.join(', ')}`) }
            case 'assertNoBrokenImages':
            case 'assertNoMissingImages': {
                await target.waitForLoadState('load', limit)
                const found = await root.evaluate(() => Array.from(document.images).filter(image => image.complete && image.naturalWidth === 0).map(image => image.src))
                return check(!found.length, `Expected no broken images, but found ${found.length}: ${found.join(', ')}`)
            }
            case 'assertNoAccessibilityIssues': return accessible(a ?? 1)
            default: throw new Refused('Unknown browser operation: ' + method)
        }
    }

    // A relative path is one of the PHP process.
    const files = given => Array.isArray(given) ? given.map(files) : typeof given === 'string' ? path.resolve(place.cwd, given) : given

    // PHP's ===: a list and an object are both arrays there, in the order of their keys.
    function same(actual, expected) {
        if (actual === null || expected === null || typeof actual !== 'object' || typeof expected !== 'object') return actual === expected
        const [left, right] = [Object.entries(actual), Object.entries(expected)]
        return left.length === right.length && left.every(([key, value], i) => key === right[i][0] && same(value, right[i][1]))
    }

    async function locate(root, steps, method, args, limit) {
        const build = steps => steps.reduce((locator, [name, given]) => locator[name](...given), root)
        const locator = build(steps)
        const options = {...limit, ...args.at(-1)}
        switch (method) {
            case 'click': case 'dblclick': case 'hover': case 'tap': case 'check': case 'uncheck': case 'clear': case 'focus': case 'selectText':
            case 'scrollIntoViewIfNeeded': return locator[method](args.length ? options : limit)
            case 'innerText': case 'innerHTML': case 'inputValue': case 'textContent': case 'isEnabled': case 'isDisabled': case 'isEditable':
            case 'isChecked': return locator[method](limit)
            case 'count': return size(locator)
            case 'isVisible': case 'isHidden': case 'allInnerTexts': case 'allTextContents': return locator[method]()
            case 'boundingBox': return locator.boundingBox(limit)
            case 'getAttribute': return locator.getAttribute(args[0], limit)
            case 'fill': case 'press': return locator[method](String(args[0]), {...limit, ...args[1]})
            case 'type': return locator.pressSequentially(String(args[0]), {...limit, ...args[1]})
            case 'selectOption': await locator.selectOption([args[0]].flat().map(String), limit); return
            case 'setInputFiles': return locator.setInputFiles(files(args[0]), limit)
            case 'waitFor': return locator.waitFor({...limit, ...args[0]})
            case 'evaluateAll': return locator.evaluateAll(new Function('elements', `return (${args[0]})(elements)`))
            case 'dragTo': return locator.dragTo(build(args[0]), {...limit, ...args[1]})
            case 'screenshot': {
                const {type, quality, animations, caret, scale} = args[0] ?? {}
                return (await locator.first().screenshot({type, quality, animations, caret, scale, ...limit})).toString('base64')
            }
            default: throw new Refused('Unknown locator operation: ' + method)
        }
    }

    // PEST_SCREENSHOTS_DIR keeps the captures. Without it they are taken and left out.
    async function capture(name, shoot) {
        const directory = place.env.PEST_SCREENSHOTS_DIR
        if (!directory) return void await shoot(undefined)
        const file = String(name ?? 'screenshot').replace(/\.png$/i, '')
        if (!/^[a-zA-Z0-9_-][a-zA-Z0-9_. -]*$/.test(file)) throw new Refused('Expected a plain screenshot name')
        const folder = path.resolve(place.cwd, directory)
        fs.mkdirSync(folder, {recursive: true})
        await shoot(path.join(folder, file + '.png'))
    }

    async function accessible(level) {
        const levels = ['critical', 'serious', 'moderate', 'minor']
        if (!levels[level]) throw new Refused('The accessibility issue level must be between 0 and 3')
        const plugin = 'vendor/pestphp/pest-plugin-browser/resources/js/axe.min.js'
        const file = [place.env.PEST_BROWSER_AXE_PATH, plugin, path.join(place.env.UNIT_LARAVEL_ROOT ?? '.', plugin)]
            .filter(Boolean).map(file => path.resolve(place.cwd, file)).find(file => fs.existsSync(file))
        if (!file) throw new Refused('Missing axe.min.js: set PEST_BROWSER_AXE_PATH')
        await page.waitForLoadState('networkidle', {timeout: now})
        const axe = fs.readFileSync(file, 'utf8')
        for (const frame of page.frames()) if (await frame.evaluate(() => typeof window.axe === 'undefined')) await frame.evaluate(axe)
        const issues = (await page.evaluate(() => window.axe.run().then(result => result.violations.map(({id, impact, nodes}) => ({id, impact, targets: nodes.map(node => node.target.join(' '))})))))
            .filter(issue => levels.indexOf(issue.impact) <= level)
        check(!issues.length, 'Accessibility issues: ' + issues.map(issue => `${issue.id} (${issue.impact}) ${issue.targets.join(', ')}`).join('; '))
    }

    // limit: how long Pest repeats a call. once: how long Playwright waits in a call that Pest does not repeat.
    async function perform(method, args, frame, limit, once) {
        timeout = limit
        now = once
        if (method === 'open') return open(...args)
        const root = frames[frame]
        if (!root) throw new Refused('The page did not open')
        if (ONCE.has(method)) return command(root, method, args)
        // Pest repeats any other call until it holds, each time with what is left of the deadline.
        const end = Date.now() + timeout
        try {
            while (Date.now() < end) {
                now = Math.max(1, end - Date.now())
                try {
                    return await command(root, method, args)
                } catch (error) {
                    if (error instanceof Refused) throw error
                    await new Promise(done => setTimeout(done, 10))
                }
            }
        } finally {
            now = once
        }
        return command(root, method, args)
    }

    // Its page closes with the end of the commands, also when one of them still waits. Playwright answers a second
    // close() at once, while the first one goes on: both wait for the same.
    let closing
    const close = async () => { if (context) await (closing ??= context.close()) }
    input.once('end', () => close().catch(() => {}))
    const lines = createInterface({input, crlfDelay: Infinity})
    try {
        for await (const line of lines) {
            try {
                const value = await perform(...JSON.parse(line))
                output.write(JSON.stringify({value}) + '\n')
            } catch (error) {
                output.write(JSON.stringify({error: error.message, url: page?.url()}) + '\n')
            }
        }
    } finally {
        if (browser) await browsers.give(browser, close)
    }
}

// A page alone, with its own browser: PHP started this process.
const alone = {take: () => chromium.launch(), give: browser => browser.close()}

// The contexts of a browser share its clipboard, which a paste reads without a permission. An empty copy of a
// page that no test sees leaves nothing in it.
const blank = new WeakMap()
async function emptyClipboard(browser) {
    if (!blank.has(browser)) blank.set(browser, await (await browser.newContext()).newPage())
    const emptied = await blank.get(browser).evaluate(() => {
        addEventListener('copy', event => {
            event.preventDefault()
            event.clipboardData.setData('text/plain', '')
        }, {once: true})
        return document.execCommand('copy')
    })
    if (!emptied) throw new Error('The clipboard is not empty')
}

// Every page of the test process. A browser has one of them at a time, so what its contexts share, as the
// clipboard, never reaches a case that runs meanwhile.
function serve(address) {
    const idle = [chromium.launch()] // while PHP boots the application of the first case
    idle[0].catch(() => {})
    const end = browser => within(browser.close()).catch(() => {})
    const browsers = {
        async take() {
            while (idle.length) {
                const browser = await idle.pop()
                if (browser?.isConnected()) return browser
            }
            return chromium.launch()
        },
        async give(browser, close) {
            // The case waits for its context to close, and for nothing else.
            const closed = await within(close()).then(() => true, () => false)
            if (!closed) return end(browser)
            idle.push(within(emptyClipboard(browser)).then(() => browser, () => end(browser)))
        },
    }
    const server = createServer({allowHalfOpen: true}, socket => {
        socket.on('error', () => socket.destroy())
        let head = Buffer.alloc(0)
        const start = data => {
            head = Buffer.concat([head, data])
            const end = head.indexOf(10)
            if (end < 0) return
            socket.off('data', start).pause()
            if (head.length > end + 1) socket.unshift(head.subarray(end + 1))
            run(socket, socket, JSON.parse(head.subarray(0, end)), browsers).catch(error => console.error(error.message)).finally(() => socket.end())
        }
        socket.on('data', start)
    }).listen(address)
    // Also after a signal, which Playwright answers with the end of this process.
    process.on('exit', () => fs.rmSync(path.dirname(address), {recursive: true, force: true}))
    // The test process ended. Playwright kills the browsers that are left when this process ends.
    process.stdin.on('end', async () => {
        setTimeout(() => process.exit(), LIMIT)
        server.close()
        const all = await Promise.allSettled(idle)
        await Promise.allSettled(all.map(({value}) => value?.close()))
        process.exit()
    }).resume()
}

if (process.argv[2]) serve(process.argv[2])
else run(process.stdin, process.stdout, {cwd: process.cwd(), env: process.env}, alone).catch(error => { console.error(error.message); process.exitCode = 1 })
