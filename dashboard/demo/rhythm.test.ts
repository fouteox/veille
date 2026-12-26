import {expect, test} from 'vite-plus/test'
import {schedule, visits} from './rhythm.ts'
import {DAY} from './time.ts'

const NOW = Date.UTC(2026, 11, 22, 15) / 1000

for (const [name, rhythm] of Object.entries({
  'many visits': visits(118_000, 2),
  'a few visits': visits(5, 3),
  'a schedule': schedule(600, 120)
})) {
  test(`${name}: each date is counted once`, () => {
    const last = rhythm.count(NOW)
    for (const index of [last - 2, last - 1, last]) {
      expect(rhythm.count(rhythm.at(index) - 0.001)).toBe(index - 1)
      expect(rhythm.count(rhythm.at(index) + 0.001)).toBe(index)
    }
    expect(rhythm.at(last)).toBeLessThanOrEqual(NOW)
    expect(rhythm.at(last + 1)).toBeGreaterThan(NOW)
  })
}

test('a task that runs when a step of a chart starts belongs to that step', () => {
  const rhythm = schedule(600)
  const at = rhythm.at(rhythm.count(NOW))
  expect(rhythm.count(at)).toBe(rhythm.count(NOW) - 1)
})

test('a day has its number of visits, and more of them in the afternoon than at night', () => {
  const {count} = visits(10_000, 1)
  expect((count(NOW) - count(NOW - 28 * DAY)) / 28).toBeCloseTo(10_000, -3)
  // In Paris, as in the other tests.
  const [night, afternoon] = [3, 15].map(hour => {
    const at = Date.UTC(2026, 11, 22, hour - 1) / 1000
    return count(at + 1800) - count(at - 1800)
  })
  expect(afternoon).toBeGreaterThan(2 * (night ?? Infinity))
})
