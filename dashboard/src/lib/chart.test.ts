import {expect, test} from 'vite-plus/test'
import {ceiling, gap, longest, marks, steps} from './chart.ts'
import type {Period} from './period.ts'
import {NOON, chart} from './testing.ts'

const HOUR = 3600
const DAY = 24 * HOUR
const seconds = (date: string) => Date.parse(date) / 1000

test('every step has a value, the current one included', () => {
  const list = steps(
    chart({
      points: [
        [NOON + 60, 5, 1, 900],
        [NOON + 180, 7, 0, null]
      ]
    })
  )
  expect(list.map(({value}) => value)).toEqual([0, 5, 0, 7])
  expect(list.map(({errors}) => errors)).toEqual([0, 1, 0, 0])
  expect(list.map(({p95}) => p95)).toEqual([null, 900, null, null])
})

test('a scale stops at a round number', () => {
  for (const [most, top] of [
    [0, 1],
    [1, 1],
    [5, 5],
    [11, 20],
    [1001, 2000],
    [620_000, 1_000_000]
  ] as const)
    expect(ceiling([null, most])).toBe(top)
})

test('a scale of durations stops at a round number of minutes or hours', () => {
  const minute = 60e6
  for (const [most, top] of [
    [0, 1],
    [31e6, 50e6],
    [minute, 100e6],
    [61e6, 2 * minute],
    [11 * minute, 20 * minute],
    [61 * minute, 120 * minute]
  ] as const)
    expect(longest([null, most])).toBe(top)
})

test('the marks are on round hours, and midnight gives the date', () => {
  const texts = (period: Period, start: number, step: number, length: number) =>
    marks(chart({start, step, now: start + length}), period).map(({text}) => text)
  // The last one, 12:00, would be cut at the edge.
  expect(texts('24h', NOON - 1.5 * HOUR, 900, DAY)).toEqual(['16:00', '20:00', 'Oct 5', '04:00', '08:00'])
  // On March 29, 2026, 02:10 does not exist here: no mark is set twice.
  const spring = seconds('2026-03-29T00:55:00Z')
  expect(texts('1h', spring, 60, HOUR)).toEqual(['03:00', '03:10', '03:20', '03:30', '03:40', '03:50'])
  // On October 25, 02:10 exists twice: the second one has its marks as well. That of 02:00 would be cut.
  const autumn = seconds('2026-10-25T00:57:00Z')
  expect(texts('1h', autumn, 60, HOUR)).toEqual(['02:10', '02:20', '02:30', '02:40', '02:50'])
  // Over a month, one mark per week.
  expect(texts('30d', NOON, 21_600, 30 * DAY)).toEqual(['Oct 7', 'Oct 14', 'Oct 21', 'Oct 28'])
})

test('a day of 25 hours keeps its marks at midnight', () => {
  const start = seconds('2026-10-21T12:00:00Z')
  const week = marks(chart({start, step: 7200, now: start + 7 * DAY}), '7d')
  expect(week.map(({text}) => text)).toEqual(['Oct 22', 'Oct 23', 'Oct 24', 'Oct 25', 'Oct 26', 'Oct 27', 'Oct 28'])
  const [before = 0, change = 0, after = 0] = week.slice(2, 5).map(({x}) => x)
  expect((after - change) / (change - before)).toBeCloseTo(25 / 24)
})

test('an incomplete period says so', () => {
  expect(gap(chart())).toBe('')
  expect(gap(chart({events_since: NOON + 60}))).toBe('Lost events have only been counted since Oct 4, 14:01.')
  expect(gap(chart({events_since: NOON + 60}), true)).toMatch(/^Runs kept since Oct 4, 14:01\./)
  expect(gap(chart({retained_since: NOON + 60, events_since: NOON + 60}))).toBe('Data kept since Oct 4, 14:01 only.')
})
