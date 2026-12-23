import {readFileSync} from 'node:fs'
import {expect, test} from 'vite-plus/test'
import {LEAST_PEAK, LIST_LIMIT, TOTALS_LIMIT, TRACE_LIMIT, USERS_LIMIT} from './limits.ts'

const server = (path: string) => readFileSync(new URL(`../../../crates/veille-server/${path}`, import.meta.url), 'utf8')
const found = (path: string, pattern: RegExp) => [...server(path).matchAll(pattern)].map(([, value]) => Number(value))

test('the limits shown are those of the server', () => {
  for (const name of ['costs', 'exceptions', 'issues', 'n_plus_one', 'runs', 'slow_requests'])
    expect(found(`src/storage/queries/${name}.sql`, /ORDER BY .* LIMIT (\d+)$/gm), name).toEqual([LIST_LIMIT])
  expect(found('src/storage/queries/totals.sql', /ORDER BY .* LIMIT (\d+)$/gm)).toEqual([TOTALS_LIMIT])
  // One more than what is shown: the screen then knows that there are others.
  expect(new Set(found('src/storage/queries/track_issues.sql', /users.* LIMIT (\d+)/g))).toEqual(
    new Set([USERS_LIMIT + 1])
  )
  expect(found('src/storage/trace.rs', /MAX_ROWS: usize = (\d+)/g)).toEqual([TRACE_LIMIT + 1])
  expect(found('src/storage/traffic.rs', /LEAST_PEAK: u64 = (\d+)/g)).toEqual([LEAST_PEAK])
})
