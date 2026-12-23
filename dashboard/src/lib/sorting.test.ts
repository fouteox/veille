import {expect, test} from 'vite-plus/test'
import {arrange, type Order} from './sorting.ts'

const total = (key: string, failures: number, p95_us: number | null, client_errors = 0) => ({
  kind: 'request',
  key,
  label: `GET /${key}`,
  hits: 9,
  failures,
  client_errors,
  client_errors_by_status: {},
  mean_us: null,
  p95_us,
  trace_id: '7'
})

test('a list is sorted by errors, client errors or duration, the unknown durations last', () => {
  const rows = [total('fast', 0, 10), total('broken', 3, 20, 2), total('unknown', 0, null, 7), total('slow', 5, 30)]
  const keys = (order: Order) => arrange(rows, order).map(({key}) => key)
  expect(keys('')).toEqual(['fast', 'broken', 'unknown', 'slow'])
  expect(keys('errors')).toEqual(['slow', 'broken'])
  expect(keys('client_errors')).toEqual(['unknown', 'broken'])
  expect(keys('longest')).toEqual(['slow', 'broken', 'fast', 'unknown'])
})
