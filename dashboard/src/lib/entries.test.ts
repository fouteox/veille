import {expect, test} from 'vite-plus/test'
import {bits, statuses} from '../../../protocol/v1.json' with {type: 'json'}
import type {EventKind} from './api/schemas.ts'
import {answer, isRed, levelName, origin, outcome, spent} from './entries.ts'

test('only a request has a status in figures', () => {
  const said = (kind: EventKind, status: number) => outcome({kind, status, flags: 0})
  expect(said('request', 404)).toBe('404')
  expect(said('job', 200)).toBe('Succeeded')
  expect(said('command', 500)).toBe('Failed')
  expect(said('task', 500)).toBe('Failed')
})

test('a job says whether it will run again', () => {
  const said = (status: number, flags: number) => outcome({kind: 'job', status, flags})
  expect(said(200, bits.requeued)).toBe('Requeued')
  expect(said(200, bits.requeued | bits.exception)).toBe('Requeued, error reported')
  expect(said(500, bits.requeued | bits.exception)).toBe('Failed, will retry')
  expect(said(500, bits.exception)).toBe('Failed for good')
})

test('an error sent on its own is not taken for the result of the run', () => {
  const said = (status: number, kind: EventKind = 'command') =>
    outcome({kind, status, flags: bits.counted | bits.exception})
  expect(said(statuses.error_only)).toBe('Reported error')
  expect(said(statuses.error_only, 'request')).toBe('Reported error')
  // A command started by a task has the same flag, with its own result.
  expect(said(200)).toBe('Succeeded, error reported')
})

test('an outgoing request shows its status, or that nobody answered', () => {
  expect([204, 503, statuses.no_answer].map(answer)).toEqual(['204', '503', 'No answer'])
})

test('a level has the name Laravel gives it, or the closest one below', () => {
  expect([0, 100, 249, 300, 599].map(levelName)).toEqual(['debug', 'debug', 'info', 'warning', 'emergency'])
})

test('red: a failure, or an error reported by the application', () => {
  expect(isRed({status: 404, flags: 0})).toBe(false)
  expect(isRed({status: 500, flags: 0})).toBe(true)
  expect(isRed({status: 200, flags: bits.exception})).toBe(true)
})

test('what is unknown is left out', () => {
  expect(spent({status: 200, flags: bits.background, duration_us: 5})).toBe('—')
  expect(spent({status: statuses.error_only, flags: bits.counted, duration_us: 5})).toBe('—')
  expect(spent({status: 200, flags: bits.counted, duration_us: 5})).toBe('5μs')
  const nothing = {attempt: 0, queue: '', server: '', release: ''}
  expect(origin(nothing)).toEqual([])
  expect(origin({attempt: 2, queue: 'high', server: 'web-1', release: '4f1c'})).toEqual([
    'attempt 2',
    'queue high',
    'web-1',
    'version 4f1c'
  ])
})
