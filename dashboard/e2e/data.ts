import type {InferOutput} from 'valibot'
import type {
  Chart,
  Cost,
  EventKind,
  Exceptions,
  Issue,
  Issues,
  ListedIssue,
  LiveCounts,
  LineBefore,
  LogLine,
  LogPage,
  Occurrence,
  Runs,
  Total,
  TraceEvent,
  Traffic
} from '#lib/api/schemas.ts'
import * as neutral from '#lib/testing.ts'
import {SEEN} from '#lib/testing.ts'
import protocol from '../../protocol/v1.json' with {type: 'json'}

// The answers of a small, imaginary application. The clock of the browser is stopped at NOW.

export const NOW = '2026-12-22T12:00:00Z'

const origin = {attempt: 2, waited_us: 1500, queue: 'high', server: 'web-1', release: '4f1c'}

export const issue = (id: number, type: Issue['type'], more: Partial<Issue> = {}): Issue =>
  neutral.issue({id, type, ...more})

export const occurrence = (message: string, more: Partial<Occurrence> = {}): Occurrence =>
  neutral.occurrence({...origin, message, ...more})

export const exception = (
  name: string,
  more: Partial<InferOutput<typeof Exceptions>[number]> = {}
): InferOutput<typeof Exceptions>[number] => ({
  exception_class: name,
  message: 'refused',
  stack: `app/${name}.php:1\nvendor/a.php:2`,
  hits: 4321,
  users: 321,
  distinct_messages: 21,
  last_seen: SEEN,
  trace_id: '7',
  issue: 3,
  ...more
})

export const total = (
  kind: string,
  key: string,
  label: string,
  hits: number,
  failures: number,
  more: Partial<Total> = {}
): Total => ({
  kind,
  key,
  label,
  hits,
  failures,
  client_errors: 0,
  client_errors_by_status: {},
  // An average is rarely a whole number.
  mean_us: 1500.4,
  p95_us: 999_999,
  trace_id: '7',
  ...more
})

export const cost = (key: string, label: string | null, failures = 2): Cost => ({
  key,
  label,
  hits: 3,
  failures,
  total_us: 1500,
  overall_us: 6000,
  mean_us: 500,
  p95_us: 700,
  trace_id: '7'
})

export const run = (
  status: number,
  flags: number,
  trace_id: string | null,
  waited_us = 1500
): InferOutput<typeof Runs>[number] => ({
  ...origin,
  started_at: SEEN,
  kind: 'job',
  status,
  flags,
  duration_us: 2_500_000,
  waited_us,
  query_count: 1234,
  query_us: 8000,
  trace_id
})

const TRACE_START = 1_766_000_000_000_000
export const event = (kind: EventKind, more: Partial<TraceEvent> = {}): TraceEvent =>
  neutral.event({kind, key: '3', start_us: TRACE_START, duration_us: 999_999, ...more})
/** A query, an outgoing request or a line of the log, this long after the start of its entry. */
export const detail = (kind: 'query' | 'http' | 'log', after_us: number, more: Partial<TraceEvent> = {}): TraceEvent =>
  event(kind, {flags: 3, start_us: TRACE_START + after_us, duration_us: 2000, ...more})

// Three steps: ten calls, none, then four, one of them with an error, in the current step.
// It starts at 19:59 in Paris: 20:00 is a mark of its axis.
const START = Date.UTC(2025, 11, 17, 18, 59) / 1000
export const chart: Chart = neutral.chart({
  start: START,
  now: START + 125,
  retained_since: START,
  events_since: START,
  points: [
    [START, 10, 0, 2000],
    [START + 120, 4, 1, 900_000]
  ]
})

export const traffic: Traffic = {
  todo: [3, 4, 5, 6, 7],
  level: 2,
  requests_per_hour: 24_720,
  window_minutes: 20,
  known_minutes: 20_160,
  peak: 11_400,
  silent_since: null
}

export const counts: LiveCounts = {accepted: 1005, stored: 1003, failed: 1, lost: 2}

/** One of each type. */
export const issues = {
  exception: issue(3, 'exception', {
    exception_class: 'Refusal',
    message: 'balance',
    stack: 'app/A.php:1\nvendor/a.php:2',
    reopened: true,
    users: 101,
    entry_kind: null,
    first_release: 'v1',
    last_release: 'v2',
    newest_release: 'v3'
  }),
  failure: issue(4, 'failure', {status: 502, cause_host: 'api.test', cause_status: 503}),
  slow: issue(5, 'slow_request', {duration_us: 1_540_000, limit: 1_000_000}),
  repeated: issue(6, 'n_plus_one', {
    query: 'select 9',
    trace_id: null,
    repeats: 12,
    limit: 5,
    stack: 'app/Other.php:9',
    query_location: 'app/Blog.php:14'
  }),
  missed: issue(7, 'missed_task', {
    entry_kind: 'task',
    scheduled_at: SEEN,
    next_run_at: '2026-12-22T23:12:09Z',
    trace_id: null
  })
}

const repeated = {label: 'GET /a', kind: 'request', entries: 2, median: 7, max: 12, total: 19, trace_id: '7'}

export const listed = (list: ListedIssue[], more = false): InferOutput<typeof Issues> => ({issues: list, more})

/** A line of the log, that many seconds after the others began. */
export const logged = (
  message: string,
  level: keyof typeof protocol.levels,
  second: number,
  trace = '8'
): LogPage['lines'][0] => ({
  start_us: (Date.parse(SEEN) + second * 1000) * 1000,
  level: protocol.levels[level],
  message,
  cut: false,
  trace_id: trace
})

/** A line that came with an error, and the same one in the whole log. */
export const before = (line: LogLine, whole: LogLine | null = null): LineBefore => ({...line, whole})

/** What each address answers. The state of the issues is part of their address, the rest of a query is not. */
export const answers = (): Record<string, unknown> => ({
  'issues?state=todo': listed(Object.values(issues)),
  'issues?state=resolved': listed([]),
  'issues?state=ignored': listed([]),
  'issues/3': {
    issue: issues.exception,
    occurrences: [
      occurrence('balance'),
      occurrence('another', {kind: 'job', label: 'App\\Jobs\\Send', flags: 4, repeats: 3, trace_id: null})
    ],
    log: [
      ...['Cart opened', 'Order received', 'Card read', 'Address checked'].map(text => before(neutral.line(text))),
      before(neutral.line('Bank called again', 250), {
        ...neutral.line('Bank called again order=290255', 250),
        cut: true
      }),
      before({...neutral.line('Stock is low, one left', 300), cut: true})
    ]
  },
  'issues/4': {issue: issues.failure, occurrences: [], log: []},
  losses: [],
  exceptions: [exception('Alpha'), exception('Beta')],
  // The events that carried the texts of the second one were lost.
  'n-plus-one': [
    {...repeated, query: 'select 9', query_location: 'app/Blog.php:14', issue: 6},
    {...repeated, query: null, query_location: '', issue: null}
  ],
  routes: [total('request', '5', 'GET /a', 1234, 1200, {client_errors: 34, client_errors_by_status: {404: 34}})],
  'slow-requests': [
    {label: 'GET /slow', status: 500, duration_us: 1_540_000, occurred_at: SEEN, trace_id: '7'},
    {label: 'GET /long', status: 404, duration_us: 1_020_000, occurred_at: SEEN, trace_id: '8'}
  ],
  // The event that carried the text of the second one was lost.
  queries: [cost('4', 'select 9'), cost('9', null)],
  'outgoing-requests': [cost('8', 'api.test')],
  // A scheduled task can have the name of the job it starts.
  jobs: [
    total('job', '3', 'App\\Jobs\\Send', 12, 2),
    total('task', '3', 'App\\Jobs\\Send', 1, 0),
    total('command', '8', 'artisan report', 1, 0)
  ],
  // The wait in the second queue is unknown.
  queues: [total('queue', '1', 'high', 12, 2), total('queue', '2', 'slow', 1, 0, {mean_us: null, p95_us: null})],
  'runs/job/3': [run(200, 5, '7'), run(500, 4 | 32, null), run(500, 68, null, 0)],
  'runs/task/3': [],
  // Written by a request, then outside of any entry.
  log: {
    lines: [
      logged('Order 290255 refused', 'error', 3),
      logged(`Stock is low, ${'one left '.repeat(40)}`, 'warning', 2),
      logged('Order 290255 received from [email] user_id=4821', 'info', 1, '7')
    ],
    next: '20000-101',
    reached_us: Date.parse(SEEN) * 1000,
    any: true
  },
  'traces/7': [
    event('job', {...origin, label: 'App\\Jobs\\Send', flags: 33, user: '00ff00ff00ff00ff', repeat_key: null})
  ],
  // A request that repeats a query, then a job with an exception.
  'traces/8': [
    event('request', {
      label: 'GET /blog',
      query_count: 14,
      query_us: 26_000,
      repeat_max: 12,
      repeat_key: '20',
      http_count: 2,
      http_us: 4000,
      issues: [
        {id: 5, type: 'slow_request'},
        {id: 6, type: 'n_plus_one'}
      ]
    }),
    detail('query', 1000, {key: '19', label: 'select * from "posts"'}),
    ...Array.from({length: 12}, (_, index) =>
      detail('query', 10_000 * (index + 1), {key: '20', label: index ? '' : 'select * from "users" where "id" = ?'})
    ),
    detail('query', 200_000, {key: '21', label: 'insert into "logs"', status: 500}),
    detail('http', 300_000, {key: '22', label: 'api.test', status: 503}),
    detail('http', 400_000, {key: '23', label: 'stock.test:8443', status: 599}),
    detail('http', 450_000, {key: '27', label: 'cdn.test', status: 404}),
    event('job', {
      ...origin,
      entry_id: '2',
      start_us: TRACE_START + 1_500_000,
      label: 'App\\Jobs\\Send',
      status: 500,
      flags: 5,
      exception_class: 'DomainException',
      message: 'No model',
      stack: 'app/Jobs/Send.php:12\nvendor/a.php:2',
      issues: [{id: 3, type: 'exception'}]
    }),
    detail('log', 1_600_000, {entry_id: '2', key: '25', label: 'Stock is low, one left', status: 300, duration_us: 0}),
    detail('log', 1_700_000, {entry_id: '2', key: '26', label: 'Bank unreachable', status: 400, duration_us: 0}),
    // In the middle of the job.
    detail('query', 2_000_000, {entry_id: '2', key: '24', label: 'delete from "queue"', flags: 3 | 16})
  ],
  traffic,
  applications: [{id: 1, name: 'Shop', todo: 5, received: true, repository: null}],
  // From the middle of the second step.
  'charts/exceptions?period=30d': {...chart, retained_since: START + 90, events_since: START + 90},
  'charts/routes?key=5': {...chart, label: 'GET /a'},
  'charts/runs-job': {...chart, label: 'App\\Jobs\\Send', events_since: START + 60},
  charts: chart
})
