'use strict'
const { chromium } = require('playwright')
const { createInterface } = require('node:readline')
const assert = require('node:assert/strict')

async function run() {
    const browser = await chromium.launch()
    try {
        const page = await browser.newPage()
        const errors = []
        page.on('pageerror', error => errors.push(error.message))
        const target = selector => page.locator(selector).first()
        async function command(method, args) {
            const [a, b, delay] = args
            switch (method) {
                case 'navigate': {
                    const url = new URL(a, process.env.UNIT_BROWSER_URL || undefined)
                    if (!['http:', 'https:'].includes(url.protocol)) throw new Error('Expected HTTP test frontend')
                    await page.goto(url.href, {waitUntil:'domcontentloaded'})
                    return
                }
                case 'addInitScript': return page.context().addInitScript({content:a})
                case 'screenshot': {
                    const {type, quality, animations, caret, scale} = b
                    const data = await target(a).screenshot({type, quality, animations, caret, scale})
                    return data.toString('base64')
                }
                case 'url': return page.url()
                case 'script': return page.evaluate(a)
                case 'wait': return page.waitForTimeout(a * 1000)
                case 'click': return target(a).click()
                case 'fill': return target(a).fill(String(b))
                case 'type':
                case 'typeSlowly': return target(a).pressSequentially(String(b), {delay:delay ?? 0})
                case 'select': await target(a).selectOption(String(b)); return
                case 'attach': return target(a).setInputFiles(b)
                case 'keys':
                    for (const key of args.slice(1)) await target(a).press(Array.isArray(key) ? key.join('+') : key)
                    return
                case 'assertNoJavaScriptErrors': assert.deepEqual(errors, []); return
                case 'assertPathIs': return page.waitForURL(url => url.pathname === a)
                case 'assertUrlIs': return page.waitForURL(url => url.href === a)
                case 'assertVisible': return target(a).waitFor({state:'visible'})
                case 'assertPresent': return target(a).waitFor({state:'attached'})
                case 'assertMissing': return target(a).waitFor({state:'hidden'})
                case 'assertValue': assert.equal(await target(a).inputValue(), String(b)); return
                case 'assertSee':
                case 'assertDontSee':
                    return page.waitForFunction(([text, expected]) => document.body.innerText.includes(text) === expected,
                        [a, method === 'assertSee']).then(handle => handle.dispose())
                default: throw new Error('Unknown browser operation: ' + method)
            }
        }
        const lines = createInterface({input:process.stdin, crlfDelay:Infinity})
        for await (const line of lines) {
            try {
                const [method, args] = JSON.parse(line)
                const value = await command(method, args)
                process.stdout.write(JSON.stringify({value}) + '\n')
            } catch (error) {
                process.stdout.write(JSON.stringify({error:error.message}) + '\n')
            }
        }
    } finally {
        await browser.close()
    }
}
run().catch(error => { console.error(error.message); process.exitCode = 1 })
