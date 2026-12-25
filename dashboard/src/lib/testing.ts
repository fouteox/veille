import type {Chart, Issue, LogLine, Occurrence, TraceEvent} from './api/schemas.ts'

// What the tests share, those of e2e included: answers of the API with nothing special in them.

/** The spaces of French numbers are not ordinary ones. */
export const plain = (text: string): string => text.replaceAll(/[\u00a0\u202f]/g, ' ')

/** The evening of December 21 in UTC, the 22 at 00:12:09 in Paris. */
export const SEEN = '2026-12-21T23:12:09Z'

const origin = {attempt: 0, waited_us: 0, queue: '', server: '', release: ''}

export const event = (more: Partial<TraceEvent> = {}): TraceEvent => ({
  ...origin,
  entry_id: '1',
  start_us: 0,
  kind: 'request',
  key: '',
  status: 200,
  duration_us: 100,
  flags: 1,
  query_count: 0,
  query_us: 0,
  repeat_max: 0,
  repeat_key: null,
  http_count: 0,
  http_us: 0,
  user: null,
  exception_class: '',
  label: '',
  message: '',
  stack: '',
  issues: [],
  ...more
})

export const issue = (more: Partial<Issue> = {}): Issue => ({
  id: 3,
  type: 'exception',
  state: 'todo',
  newest_release: '',
  reopened: false,
  entry_kind: 'request',
  label: 'GET /a',
  exception_class: '',
  message: '',
  stack: '',
  query: '',
  query_location: '',
  hits: 1234,
  users: 0,
  first_seen: '2026-12-20T08:00:00Z',
  last_seen: SEEN,
  first_release: '',
  last_release: '',
  status: 200,
  duration_us: 1500,
  repeats: 0,
  limit: 0,
  cause_host: '',
  cause_status: 0,
  trace_id: '7',
  scheduled_at: null,
  next_run_at: null,
  ...more
})

export const occurrence = (more: Partial<Occurrence> = {}): Occurrence => ({
  ...origin,
  occurred_at: SEEN,
  kind: 'request',
  label: 'GET /a',
  message: '',
  status: 500,
  flags: 5,
  duration_us: 1500,
  repeats: 0,
  trace_id: '7',
  ...more
})

export const line = (message: string, level = 200, start_us = Date.parse(SEEN) * 1000): LogLine => ({
  start_us,
  level,
  message,
  cut: false
})

const DAY = 86_400
export const NOON = 20_000 * DAY + DAY / 2
export const chart = (more: Partial<Chart> = {}): Chart => ({
  label: null,
  start: NOON,
  step: 60,
  now: NOON + 185,
  retained_since: NOON,
  events_since: NOON,
  points: [],
  ...more
})
