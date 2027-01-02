import {afterEach, assert, expect, test} from 'vite-plus/test'
import {bits} from '../../../protocol/v1.json' with {type: 'json'}
import type {Issue, Repository} from './api/schemas.ts'
import {codeLinks} from './code.ts'
import {baseLocale, overwriteGetLocale} from './paraglide/runtime.js'
import {newIssue, report} from './report.ts'
import {chart, issue, line, occurrence, plain} from './testing.ts'

const message = 'Card "..." refused'
const refusal = issue({
  reopened: true,
  label: 'POST /payment',
  exception_class: 'App\\Refusal',
  message,
  stack: 'app/Payment.php:14\nvendor/laravel/framework/Pipeline.php:180',
  users: 101,
  first_release: 'v1',
  status: 500,
  cause_host: 'api.test',
  cause_status: 503
})
const seen = occurrence({label: 'POST /payment', message, server: 'web-1', release: 'v2'})

const DAY = 86_400
const START = Date.UTC(2026, 11, 14, 23) / 1000
const week = chart({
  start: START,
  step: 7200,
  now: START + 7 * DAY,
  points: Array.from({length: 20}, (_, index) => [START + index * 7200, index + 1, 0, null])
})
const occurrences = [seen, {...seen, kind: 'job', label: 'App\\Jobs\\Pay', message: 'Refused', attempt: 2} as const]
const address = 'http://veille.test/issues/3?period=7d'
const log = [line('Order received'), {...line('Stock is low, one left', 300), cut: true}]
const whole = {issue: refusal, occurrences, log, chart: week, period: '7d', address} as const
const alone = {...whole, occurrences: [], log: [], chart: null}

afterEach(() => overwriteGetLocale(() => baseLocale))

test('a copied issue can be read on its own, without Veille', () => {
  const [head, facts, stack, lines, steps, latest, last] = report(whole).split('\n\n')
  expect(head).toBe('```\nApp\\Refusal\nCard "..." refused\napi.test answered 503')
  expect(plain(facts ?? '')).toBe(`Error, 1,234 times, more than 100 users, came back
First time: December 20, 2026 at 09:00:00 GMT+1, version v1
Last time: December 22, 2026 at 00:12:09 GMT+1, in POST /payment
\`\`\``)
  expect(stack).toBe(`Stack:\n\`\`\`\n${refusal.stack}\n\`\`\``)
  expect(lines).toBe(
    'Log before the last error:\n```\n00:12:09.000 info Order received\n00:12:09.000 warning Stock is low, one left…\n```'
  )
  // Only the last steps: enough to see whether it speeds up.
  expect(steps?.split('\n')).toHaveLength(13)
  expect(steps).toMatch(/^Recent occurrences per 2 hours, .*:\nDec 15, 16:00: 9\n/)
  expect(steps).toMatch(/Dec 16, 14:00: 20$/)
  expect(latest?.split('\n').slice(1)).toEqual([
    '```',
    'Dec 22, 00:12:09 · POST /payment · 500 · 1.5ms · web-1 · version v2',
    'Dec 22, 00:12:09 · App\\Jobs\\Pay · Failed for good · 1.5ms · Refused · attempt 2 · web-1 · version v2',
    '```'
  ])
  expect(last).toBe(address)
})

test('it speaks the language of the screen', () => {
  overwriteGetLocale(() => 'fr')
  const text = plain(report(whole))
  expect(text).toContain(`Erreur, 1 234 fois, plus de 100 utilisateurs, réapparu
Première fois : 20 décembre 2026 à 09:00:00 UTC+1, version v1`)
  expect(text).toContain('\n15/12 16:00 : 9\n')
  expect(text).toContain('22/12 00:12:09 · App\\Jobs\\Pay · Échec définitif · 1,5 ms · Refused · essai 2')
})

test('it only says what is about the issue', () => {
  const repeated = {
    ...refusal,
    type: 'n_plus_one',
    exception_class: '',
    query: 'select ```9```',
    query_location: 'app/Blog.php:14',
    repeats: 12,
    users: 0,
    cause_host: '',
    state: 'ignored'
  } as const
  const text = report({...alone, issue: repeated})
  expect(text).toMatch(
    /^```\nN\+1 in POST \/payment\n12 times in the last request, app\/Blog.php:14\n\nN\+1, 1,234 times, ignored\n/
  )
  // A logged error can have none.
  expect(report({...alone, issue: {...refusal, stack: ''}})).not.toContain('Stack:')
  // The stack is that of an exception that happened in the same request.
  expect(text).not.toContain('Stack:')
  expect(text).toMatch(/\n\nRepeated SQL query:\n````\nselect ```9```\n````\n\nhttp:.*$/)
})

test('it says that an issue waits for a deployment', () => {
  const waiting = {...refusal, state: 'next_deployment'} as const
  expect(report({...alone, issue: waiting})).toMatch(/^Error, .*, resolved at next deployment$/m)
})

test('an unknown duration is not shown as zero', () => {
  const background = {...seen, kind: 'task', label: 'app:send', flags: bits.background, duration_us: 0} as const
  expect(report({...alone, occurrences: [background]})).toContain('app:send · Failed · — · web-1')
})

const linkOf = (content: Issue, service: Repository['service']) => {
  const {lineOf, issues} = codeLinks(
    {service, address: `https://${service}.com/a/shop`, folder: ''},
    content.last_release
  )
  assert(issues)
  return new URL(newIssue({issue: content, address, lineOf, issues}))
}

const form = (content: Issue) => {
  const {href, searchParams} = linkOf(content, 'github')
  return {length: href.length, title: searchParams.get('title'), body: searchParams.get('body') ?? ''}
}

test('an issue on GitHub is filled in, without what only concerns the team', () => {
  const {title, body} = form({...refusal, message: 'Card of @ann refused', last_release: 'v2'})
  expect(title).toBe('App\\Refusal: Card of @ann refused')
  expect(form({...refusal, exception_class: '*errors.errorString', message: 'no route\nto host'}).title).toBe(
    'no route'
  )
  expect(plain(body)).toBe(`\`\`\`
App\\Refusal
Card of @ann refused
api.test answered 503

Error, 1,234 times, more than 100 users, came back
First time: December 20, 2026 at 09:00:00 GMT+1, version v1
Last time: December 22, 2026 at 00:12:09 GMT+1, version v2, in POST /payment
\`\`\`

Stack:
\`\`\`
${refusal.stack}
\`\`\`

https://github.com/a/shop/blob/v2/app/Payment.php#L14
${address}`)
})

test('GitHub and GitLab accept its address, however long the issue', () => {
  const query = `select "\`\`\`${'é'.repeat(9000)}"`
  const repeated = {
    ...refusal,
    type: 'n_plus_one',
    exception_class: '',
    query,
    query_location: 'app/Blog.php:14'
  } as const
  const {length, body} = form(repeated)
  expect(length).toBeGreaterThan(5900)
  expect(length).toBeLessThanOrEqual(6000)
  // The code block ends as it began, and the links are still there.
  expect(body).toMatch(/é\n…\n````\n\nhttps:.*\/blob\/HEAD\/app\/Blog\.php#L14\nhttp:.*$/)
  const long = form({...refusal, message: `${'😀'.repeat(3000)}\nsecond line`})
  expect(Array.from(long.title ?? '')).toHaveLength(200)
  expect(long.length).toBeLessThanOrEqual(6000)
  expect(long.body).toMatch(/😀\n…\n```\n\nhttps:.*#L14\nhttp:.*$/)
  // The fence that closes a block is as long as the one that opens it.
  for (const run of [4, 400, 3000]) {
    const fenced = form({...refusal, message: `${'`'.repeat(run)}${'x'.repeat(9000)}`})
    expect(fenced.length).toBeLessThanOrEqual(6000)
    const fences = fenced.body.split('\n').filter(text => /^`+$/.test(text))
    expect(fences[0]).toBe(fences[1])
  }
  // A line that is no path does not take all the room.
  const odd = form({...refusal, stack: `${'é'.repeat(4000)}.php:3`})
  expect(odd.length).toBeLessThanOrEqual(6000)
  expect(odd.body.endsWith(`\n\n${address}`)).toBe(true)
  // GitLab accepts half of it. The longest title and the longest path leave room for the rest.
  const wide = {...refusal, message: '😀'.repeat(300)}
  for (const [content, hasFile] of [
    [repeated, true],
    // GitLab writes these stars in three characters.
    [{...refusal, message: '*'.repeat(300), stack: `app/a.php:3\n${'*'.repeat(3000)}`}, true],
    [{...wide, stack: `${'é'.repeat(70)}.php:3`}, true],
    [{...wide, stack: `${'é'.repeat(230)}.php:3`}, false]
  ] as const) {
    const link = linkOf(content, 'gitlab')
    expect(link.href).not.toContain('*')
    expect(link.href.length).toBeGreaterThan(2900)
    expect(link.href.length).toBeLessThanOrEqual(3000)
    expect(link.searchParams.get('issue[description]')?.includes('/-/blob/')).toBe(hasFile)
  }
})

test('a text hides nothing from who copies it or opens a ticket', () => {
  const hidden = 'a\u{e0041}\u202e\u200b\ufeffb 👩‍💻 ❤️'
  const texts = {...whole, issue: {...refusal, message: hidden, stack: hidden}}
  expect(report(texts)).toContain('ab 👩‍💻 ❤️')
  expect(report(texts)).not.toMatch(/[\u{e0041}\u202e\u200b\ufeff]/u)
  const {title, body} = form(texts.issue)
  expect(title + body).not.toMatch(/[\u{e0041}\u202e\u200b\ufeff]/u)
  // Once joined again, these backticks do not close the block.
  const split = {...alone, issue: {...refusal, stack: 'a\n``\u200b`\n@name'}}
  expect(report(split)).toContain('````\na\n```\n@name\n````')
})
