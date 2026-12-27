'use strict'
// Run the real page protocol. Interrupt exactly one selector read on the old
// document. Both documents have the same matches, so absence must never pass.
const assert = require('node:assert/strict')
const { spawnSync } = require('node:child_process')

if (require.main === module) {
    const cases = [
        ['assertDontSee', ['Saved'], 1, /but it was found/],
        ['assertDontSee', ['Saved'], 2, /but it was found/],
        ['assertNotPresent', ['email'], 1, /but it was found/],
        ['assertCount', ['#receipt', 0], 1, /but found 1/],
        ['assertCount', ['receipt', 0], 1, /but found 1/],
        ['assertCount', ['email', 0], 2, /but found 1/],
        // Read the group after the id and name probes. Only the second radio is checked.
        ['assertRadioNotSelected', ['choice'], 3, /Expected no radio button of \[choice\] to be selected/],
        // Explicit locator calls are one-shot and must propagate the interruption.
        ['locator', [[['locator', ['#receipt']]], 'count', []], 1, /execution context was destroyed/i],
        ['assertDontSeeIn', ['#receipt', 'Saved'], 1, /but it was found/],
    ]
    const commands = []
    for (const [method, args, index] of cases) {
        const path = '/queries?interrupt=' + index
        commands.push(commands.length ? ['navigate', [path]] : ['open', [path, {}, {}]])
        commands.push([method, args])
    }
    const input = commands.map(([method, args]) =>
        JSON.stringify([method, args, 0, 250, 10000]) + '\n').join('')
    const child = spawnSync(process.execPath, ['-r', __filename, require.resolve('./unit/page.cjs')],
        {input, encoding: 'utf8', timeout: 90000})
    assert.equal(child.status, 0, child.stderr || String(child.error))
    const replies = child.stdout.trim().split('\n').map(line => JSON.parse(line))
    assert.equal(replies.length, commands.length)
    for (const [i, [method, args, index, expected]] of cases.entries()) {
        assert.deepEqual(replies[2 * i], {})
        const result = replies[2 * i + 1]
        const label = method + JSON.stringify(args) + ' read ' + index
        assert.match(result.error ?? '', expected, label)
        assert.equal(new URL(result.url).search, '?after', label)
    }
} else {
    // Preloaded only in the adapter child. Inject below Playwright's queryCount
    // catch so a regression to count() really does turn the interruption into 0.
    const { chromium } = require('playwright')
    const launch = chromium.launch.bind(chromium)
    chromium.launch = async () => {
        const browser = await launch()
        const create = browser.newContext.bind(browser)
        browser.newContext = async options => {
            const context = await create(options)
            context.on('page', interrupt)
            return context
        }
        return browser
    }
}

function interrupt(page) {
    const selectors = page._connection.toImpl(page.mainFrame()).selectors
    let reads = 0
    page.on('framenavigated', () => { reads = 0 })
    for (const name of ['queryCount', 'queryArrayInMainWorld']) {
        const read = selectors[name].bind(selectors)
        selectors[name] = async (...args) => {
            const index = Number(new URL(page.url()).searchParams.get('interrupt'))
            if (++reads !== index) return read(...args)
            // Navigation destroys the execution context of this pending evaluation.
            try {
                await page.evaluate(() => new Promise(() => { location.search = 'after' }))
            } finally {
                await page.waitForURL('**/queries?after')
            }
        }
    }
}
