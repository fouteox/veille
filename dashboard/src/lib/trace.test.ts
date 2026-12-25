import {expect, test} from 'vite-plus/test'
import type {TraceEvent} from './api/schemas.ts'
import {event} from './testing.ts'
import {entries, foremost, type Entry} from './trace.ts'

const query = (key: string, start_us: number, more: Partial<TraceEvent> = {}) =>
  event({key, start_us, kind: 'query', flags: 3, duration_us: 10, label: '', ...more})
const repeat = (key: string, count: number, from = 1) =>
  Array.from({length: count}, (_, index) => query(key, 10 * index + from))

/** The only entry of this trace. */
function only(events: TraceEvent[]): Entry {
  const [entry, ...others] = entries(events)
  if (!entry || others.length) throw new Error(`${others.length + 1} entries`)
  return entry
}

test('ten jobs with one query each do not repeat it ten times', () => {
  const list = entries(
    Array.from({length: 10}, (_, index) => {
      const entry_id = String(index)
      return [
        event({entry_id, kind: 'job', start_us: 1000 * index, query_count: 1}),
        query('7', 1000 * index + 5, {entry_id})
      ]
    }).flat()
  )
  expect(list).toHaveLength(10)
  expect(list.every(({times, missing}) => times.get('7') === 1 && missing === 0)).toBe(true)
})

test('two keys next to each other beyond 2^53 stay different', () => {
  const entry = only([event({query_count: 2}), query('9007199254740993', 1), query('9007199254740992', 2)])
  expect([...entry.times.values()]).toEqual([1, 1])
})

test('a truncated trace knows its missing queries, and keeps the count of the agent', () => {
  const entry = only([event({query_count: 240, repeat_max: 200, repeat_key: '7'}), query('7', 9), query('7', 5)])
  expect(entry.missing).toBe(238)
  expect(entry.received).toBe(2)
  expect(entry.times.get('7')).toBe(200)
  expect(entry.lines.map(({runs}) => runs.map(({start_us}) => start_us))).toEqual([[5, 9]])
})

test('a text sent once is the text of every run', () => {
  const entry = only([
    event({query_count: 3}),
    query('7', 5, {label: 'select ?', flags: 19}),
    query('7', 9),
    query('8', 12)
  ])
  expect(entry.lines.map(({first}) => [first.label, first.cut])).toEqual([
    ['select ?', true],
    ['select ?', true],
    ['', false]
  ])
})

test('repeated queries fit on one line each, even interleaved, the others stay apart', () => {
  const entry = only([event({query_count: 14}), ...repeat('7', 5), ...repeat('8', 5, 2), ...repeat('9', 4, 3)])
  expect(entry.lines.map(({first, runs, repeated}) => [first.key, runs.length, repeated])).toEqual([
    ['7', 5, true],
    ['8', 5, true],
    ['9', 1, false],
    ['9', 1, false],
    ['9', 1, false],
    ['9', 1, false]
  ])
})

test('a query rejected by the database keeps its own line among the repeated ones', () => {
  const entry = only([event({query_count: 7}), ...repeat('7', 6), query('7', 99, {status: 500, duration_us: 0})])
  expect(entry.lines.map(({first, runs, repeated}) => [first.status, runs.length, repeated])).toEqual([
    [200, 6, true],
    [500, 1, false]
  ])
})

test('the lines of the log are neither queries nor folded together', () => {
  const line = (start_us: number, label = '') => event({kind: 'log', key: '7', start_us, flags: 3, label})
  const entry = only([
    event({query_count: 1}),
    query('7', 1, {label: 'a'}),
    ...[2, 3, 4, 5, 6].map(at => line(at)),
    line(0, 'b')
  ])
  expect(entry.lines.map(({first, repeated}) => [first.label, repeated])).toEqual([
    ['b', false],
    ['a', false],
    ...Array.from({length: 5}, () => ['b', false])
  ])
  expect([entry.received, entry.missing, entry.times.get('7')]).toEqual([1, 0, 1])
})

test('queries without their summary can still be read', () => {
  const entry = only([query('7', 50), query('7', 80)])
  expect(entry).toMatchObject({summary: null, start: 50, span: 40})
  // Their bars are drawn on this length: never on nothing.
  expect(only([query('7', 50, {duration_us: 0})]).span).toBe(1)
})

test('the entries follow their time, not their arrival', () => {
  const list = entries([
    event({entry_id: '2', kind: 'job', start_us: 900}),
    event({entry_id: '1', start_us: 100}),
    query('7', 950, {entry_id: '2'})
  ])
  expect(list.map(({id}) => id)).toEqual(['1', '2'])
})

test('a trace is about its request, else about its first job or command', () => {
  const job = event({entry_id: '1', kind: 'job', start_us: 1})
  const request = event({entry_id: '2', start_us: 2})
  expect(foremost(entries([job, request]))?.id).toBe('2')
  expect(foremost(entries([query('7', 0, {entry_id: '3'}), job]))?.id).toBe('1')
  expect(foremost([])).toBeUndefined()
})
