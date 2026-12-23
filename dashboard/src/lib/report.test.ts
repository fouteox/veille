import {afterEach, expect, test} from 'vite-plus/test'
import {bits} from '../../../protocol/v1.json' with {type: 'json'}
import {baseLocale, overwriteGetLocale} from './paraglide/runtime.js'
import {report} from './report.ts'
import {chart, issue, occurrence, plain} from './testing.ts'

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
const whole = {issue: refusal, occurrences, chart: week, period: '7d', address} as const
const alone = {...whole, occurrences: [], chart: null}

afterEach(() => overwriteGetLocale(() => baseLocale))

test('a copied issue can be read on its own, without Veille', () => {
  const [head, facts, stack, steps, latest, last] = report(whole).split('\n\n')
  expect(head).toBe('App\\Refusal\nCard "..." refused\napi.test answered 503')
  expect(plain(facts ?? '')).toBe(`Exception, 1,234 times, more than 100 users, came back
First time: December 20, 2026 at 09:00:00 GMT+1, version v1
Last time: December 22, 2026 at 00:12:09 GMT+1, in POST /payment`)
  expect(stack).toBe(`Stack:\n\`\`\`\n${refusal.stack}\n\`\`\``)
  // Only the last steps: enough to see whether it speeds up.
  expect(steps?.split('\n')).toHaveLength(13)
  expect(steps).toMatch(/^Recent occurrences per 2 hours, .*:\nDec 15, 16:00: 9\n/)
  expect(steps).toMatch(/Dec 16, 14:00: 20$/)
  expect(latest?.split('\n').slice(1)).toEqual([
    'Dec 22, 00:12:09 · POST /payment · 500 · 1.5ms · web-1 · version v2',
    'Dec 22, 00:12:09 · App\\Jobs\\Pay · Failed for good · 1.5ms · Refused · attempt 2 · web-1 · version v2'
  ])
  expect(last).toBe(address)
})

test('it speaks the language of the screen', () => {
  overwriteGetLocale(() => 'fr')
  const text = plain(report(whole))
  expect(text).toContain(`Exception, 1 234 fois, plus de 100 utilisateurs, réapparu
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
    cause_host: '',
    state: 'ignored'
  } as const
  const text = report({...alone, issue: repeated})
  expect(text).toMatch(/^N\+1 in POST \/payment\n12 times in the last request, app\/Blog.php:14\n\nN\+1, .*, ignored\n/)
  // The stack is that of an exception that happened in the same request.
  expect(text).not.toContain('Stack:')
  expect(text).toMatch(/\n\nRepeated SQL query:\n````\nselect ```9```\n````\n\nhttp:.*$/)
})

test('an unknown duration is not shown as zero', () => {
  const background = {...seen, kind: 'task', label: 'app:send', flags: bits.background, duration_us: 0} as const
  expect(report({...alone, occurrences: [background]})).toContain('app:send · Failed · — · web-1')
})
