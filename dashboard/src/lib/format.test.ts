import {expect, test} from 'vite-plus/test'
import {fields} from '../../../protocol/v1.json' with {type: 'json'}
import {ago, duration, number, percent, users} from './format.ts'
import {m} from './paraglide/messages.js'
import {plain} from './testing.ts'

const inFrench = {locale: 'fr'} as const

test('a duration changes its unit before it shows 1,000', () => {
  expect([0, 999, 999.4, 999.5, 1000, 999_499, 999_500, 1e6].map(duration)).toEqual([
    '0μs',
    '999μs',
    '999μs',
    '1ms',
    '1ms',
    '999ms',
    '1s',
    '1s'
  ])
  expect(plain(m.duration_ms({value: 1.5}, inFrench))).toBe('1,5 ms')
})

test('a duration has three digits', () => {
  expect([584, 1234.5, 16_160, 484_260, 59_949_999].map(duration)).toEqual([
    '584μs',
    '1.23ms',
    '16.2ms',
    '484ms',
    '59.9s'
  ])
})

test('beyond a minute, a duration has two units', () => {
  expect([59_950_000, 61_600_000, 3_599_499_999, 3_599_500_000, 268_500_000_000].map(duration)).toEqual([
    '1m 0s',
    '1m 2s',
    '59m 59s',
    '1h 0m',
    '74h 35m'
  ])
  expect(plain(m.duration_min({minutes: 1, seconds: 2}, inFrench))).toBe('1 min 2 s')
  expect(plain(m.duration_h({hours: 1, minutes: 5}, inFrench))).toBe('1 h 5 min')
})

test('the longest duration that a package sends says that it may be longer', () => {
  const longest = Number(fields.duration_us[2])
  expect(duration(longest)).toBe('1h 11m or more')
  expect(plain(m.duration_longest({}, inFrench))).toBe('1 h 11 min ou plus')
  // A total or a wait has no such limit.
  expect([longest - 1, longest + 1, 2 * longest].map(duration)).toEqual(['1h 12m', '1h 12m', '2h 23m'])
})

test('numbers are grouped by thousands', () => {
  expect(number(1_234_567)).toBe('1,234,567')
  expect(plain(m.number({value: 1_234_567}, inFrench))).toBe('1 234 567')
})

test('a tiny share is not zero, and a share of nothing is', () => {
  expect(percent(55, 10_000)).toBe('0.55%')
  expect(percent(1, 8)).toBe('12.5%')
  expect(percent(0, 9)).toBe('0%')
  expect(percent(1, 100_000)).toBe('less than 0.01%')
  expect(percent(0, 0)).toBe('0%')
})

test('beyond a limit, the exact number of users is not known', () => {
  expect(plain(users(1))).toBe('1 user')
  expect(plain(users(100, 100))).toBe('100 users')
  expect(plain(users(101, 100))).toBe('more than 100 users')
})

test('a date is shown at the time of the browser', () => {
  const at = '2026-12-21T23:12:09Z'
  expect(m.date_second({at})).toBe('Dec 22, 00:12:09')
  expect(m.date_minute({at})).toBe('Dec 22, 00:12')
  expect(m.date_day({at})).toBe('Dec 22')
  expect(m.date_time({at})).toBe('00:12')
  expect(m.date_clock({at: Date.parse(at) + 7})).toBe('00:12:09.007')
  expect(plain(m.date_full({at}))).toBe('December 22, 2026 at 00:12:09 GMT+1')
  expect(plain(m.date_full({at: '2026-07-01T12:00:00Z'}))).toBe('July 1, 2026 at 14:00:00 GMT+2')
  expect(m.date_second({at}, inFrench)).toBe('22/12 00:12:09')
  expect(plain(m.date_full({at}, inFrench))).toBe('22 décembre 2026 à 00:12:09 UTC+1')
})

test('the time elapsed changes its unit, and never speaks of the future', () => {
  const now = Date.parse('2026-12-22T12:00:00Z')
  for (const [at, shown] of [
    ['2026-12-22T12:00:30Z', 'just now'],
    ['2026-12-22T11:59:01Z', 'just now'],
    ['2026-12-22T11:59:00Z', '1m ago'],
    ['2026-12-22T11:00:01Z', '59m ago'],
    ['2026-12-21T12:00:01Z', '23h ago'],
    ['2026-12-21T12:00:00Z', '1d ago'],
    ['2026-09-23T12:00:00Z', '90d ago']
  ] as const)
    expect(ago(at, now)).toBe(shown)
  expect(plain(m.ago_hours({value: -12}, inFrench))).toBe('il y a 12 h')
})
