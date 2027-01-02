import * as v from 'valibot'
import {m} from '#lib/paraglide/messages.js'
import {labels} from '../../../../protocol/v1.json' with {type: 'json'}

// What each address of the API answers. Every answer is checked against its shape before it is shown, and the types
// come from these shapes. A 64-bit id is a string, a date an RFC 3339 string, a duration a number of microseconds.

/** A 64-bit number, too large for JavaScript: it stays a string. */
export const Id = v.pipe(v.string(), v.digits(), v.maxLength(20))

const count = v.number()
const microseconds = v.number()
const traceId = v.nullable(v.string())

/** The name of an entry comes from the application, except this one: it is translated. */
const Label = v.pipe(
  v.string(),
  v.transform(label => (label === labels.unmatched_route ? m.route_unmatched() : label))
)

const EventKind = v.picklist(['request', 'job', 'command', 'query', 'http', 'task', 'log'])
export type EventKind = v.InferOutput<typeof EventKind>

/** What has a list of runs of its own. */
export const RunKind = v.picklist(['job', 'command', 'task'])
export type RunKind = v.InferOutput<typeof RunKind>

export const IssueState = v.picklist(['todo', 'resolved', 'ignored'])
export type IssueState = v.InferOutput<typeof IssueState>

/** What was decided about an issue. One that waits for the next deployment is in the list of the resolved ones. */
export const Decision = v.picklist([...IssueState.options, 'next_deployment'])
export type Decision = v.InferOutput<typeof Decision>

/** Where an entry comes from. Empty or zero: unknown, or without object. */
const origin = {
  attempt: count,
  waited_us: microseconds,
  queue: v.string(),
  server: v.string(),
  release: v.string()
}

/** The number of an issue, null when there is none. */
const issueId = v.nullable(v.number())
const IssueType = v.picklist(['exception', 'failure', 'slow_request', 'n_plus_one', 'missed_task'])

const ListedIssue = v.object({
  id: v.number(),
  type: IssueType,
  state: Decision,
  /** The last version of the application that Veille met, in any issue or none. Empty when unknown. */
  newest_release: v.string(),
  /** Resolved, then seen again. */
  reopened: v.boolean(),
  entry_kind: v.nullable(EventKind),
  label: Label,
  exception_class: v.string(),
  message: v.string(),
  query: v.string(),
  /** The line of the application that repeats a query. */
  query_location: v.string(),
  hits: count,
  users: count,
  first_seen: v.string(),
  last_seen: v.string(),
  first_release: v.string(),
  last_release: v.string(),
  // What the last occurrence has shown.
  status: v.number(),
  duration_us: microseconds,
  repeats: count,
  limit: v.number(),
  /** The outgoing request that explains it. */
  cause_host: v.string(),
  cause_status: v.number(),
  trace_id: traceId,
  // Only for a missed task.
  scheduled_at: v.nullable(v.string()),
  next_run_at: v.nullable(v.string())
})
export type ListedIssue = v.InferOutput<typeof ListedIssue>
/** `more`: the server left the last ones out, only when their texts are too long for one answer. */
export const Issues = v.object({issues: v.array(ListedIssue), more: v.boolean()})

/** The stack is long: only the page of an issue has it. */
const Issue = v.object({...ListedIssue.entries, stack: v.string()})
export type Issue = v.InferOutput<typeof Issue>

/** The request, job or command where an issue happened. */
const Occurrence = v.object({
  ...origin,
  occurred_at: v.string(),
  kind: EventKind,
  label: Label,
  message: v.string(),
  status: v.number(),
  flags: v.number(),
  duration_us: microseconds,
  repeats: count,
  trace_id: traceId
})
export type Occurrence = v.InferOutput<typeof Occurrence>

/** What the application wrote to its log. */
const LogLine = v.object({
  start_us: v.number(),
  level: v.number(),
  message: v.string(),
  /** The package cut its text. */
  cut: v.boolean()
})
export type LogLine = v.InferOutput<typeof LogLine>

/** A line that came with an error. `whole`: the same with its data, when the application sends its whole log. */
const LineBefore = v.object({...LogLine.entries, whole: v.nullable(LogLine)})
export type LineBefore = v.InferOutput<typeof LineBefore>

/** Lines found by a search, the last ones first. */
export const LogPage = v.object({
  lines: v.array(v.object({...LogLine.entries, trace_id: v.string()})),
  /** Where to go on. Null once the whole period was read. */
  next: v.nullable(v.string()),
  /** The time of the oldest line looked at. */
  reached_us: v.nullable(v.number()),
  /** False as long as the application sends no line. */
  any: v.boolean()
})
export type LogPage = v.InferOutput<typeof LogPage>

export const IssueDetails = v.object({
  issue: Issue,
  occurrences: v.array(Occurrence),
  /** The last lines before its last error, the oldest first. */
  log: v.array(LineBefore)
})

export const Exceptions = v.array(
  v.object({
    exception_class: v.string(),
    message: v.string(),
    stack: v.string(),
    hits: count,
    users: count,
    distinct_messages: count,
    last_seen: v.string(),
    trace_id: traceId,
    issue: issueId
  })
)

export const RepeatedQueries = v.array(
  v.object({
    label: Label,
    kind: EventKind,
    query: v.nullable(v.string()),
    query_location: v.string(),
    entries: count,
    median: count,
    max: count,
    total: count,
    trace_id: traceId,
    issue: issueId
  })
)

/** A route, a job, a command, a scheduled task or a queue. For a queue, the duration is the wait. */
const Total = v.object({
  kind: v.string(),
  key: v.string(),
  label: Label,
  hits: count,
  failures: count,
  client_errors: count,
  client_errors_by_status: v.record(v.string(), count),
  mean_us: v.nullable(microseconds),
  p95_us: v.nullable(microseconds),
  trace_id: traceId
})
export type Total = v.InferOutput<typeof Total>
export const Totals = v.array(Total)
export const RunTotals = v.array(v.object({...Total.entries, kind: RunKind}))

export const SlowRequests = v.array(
  v.object({
    label: Label,
    status: v.number(),
    duration_us: microseconds,
    occurred_at: v.string(),
    trace_id: traceId
  })
)

export const Runs = v.array(
  v.object({
    ...origin,
    started_at: v.string(),
    kind: RunKind,
    status: v.number(),
    flags: v.number(),
    duration_us: microseconds,
    query_count: count,
    query_us: microseconds,
    trace_id: traceId
  })
)

/** An SQL query, or a host called by the application. Its label is null when the event that carried it was lost. */
const Cost = v.object({
  key: v.string(),
  label: v.nullable(v.string()),
  hits: count,
  failures: count,
  total_us: microseconds,
  /** The time of the whole list, for the share of this line. */
  overall_us: microseconds,
  mean_us: microseconds,
  p95_us: v.nullable(microseconds),
  trace_id: traceId
})
export type Cost = v.InferOutput<typeof Cost>
export const Costs = v.array(Cost)

const Loss = v.object({
  reason: v.string(),
  events: count,
  last_seen: v.string()
})
export type Loss = v.InferOutput<typeof Loss>
export const Losses = v.array(Loss)

/** An entry (request, job...) or one of its queries, outgoing requests or lines of log, depending on its flags. */
const TraceEvent = v.object({
  ...origin,
  entry_id: v.string(),
  start_us: v.number(),
  kind: EventKind,
  key: v.string(),
  status: v.number(),
  duration_us: microseconds,
  flags: v.number(),
  query_count: count,
  query_us: microseconds,
  repeat_max: count,
  repeat_key: v.nullable(v.string()),
  http_count: count,
  http_us: microseconds,
  user: v.nullable(v.string()),
  exception_class: v.string(),
  label: Label,
  message: v.string(),
  stack: v.string(),
  /** The issues it belongs to. None for a detail. */
  issues: v.array(v.object({id: v.number(), type: IssueType}))
})
export type TraceEvent = v.InferOutput<typeof TraceEvent>
export const Trace = v.array(TraceEvent)

const Repository = v.object({
  service: v.picklist(['github', 'gitlab', 'bitbucket', 'bitbucket_data_center']),
  address: v.string(),
  /** Where the application is in the repository. Empty at the root. */
  folder: v.string()
})
export type Repository = v.InferOutput<typeof Repository>

export const Applications = v.array(
  v.object({
    id: v.number(),
    /** Empty when it gives none. */
    name: v.string(),
    /** How many issues are to do. */
    todo: count,
    /** False as long as nothing arrived from it. */
    received: v.boolean(),
    /** Where its code is. Null when nobody told. */
    repository: v.nullable(Repository)
  })
)
export type Application = v.InferOutput<typeof Applications>[number]

/** The traffic of the moment, compared with the usual traffic of the site. */
export const Traffic = v.object({
  /** The ids of the issues to do. */
  todo: v.array(v.number()),
  /** From 0, calm, to 3, exceptional. Null before two full minutes. */
  level: v.nullable(v.picklist([0, 1, 2, 3])),
  /** At the busiest of the last minutes. */
  requests_per_hour: v.number(),
  window_minutes: v.number(),
  /** Minutes since the first request received. */
  known_minutes: v.number(),
  /** Null when nothing arrived before these last minutes. */
  peak: v.nullable(v.number()),
  silent_since: v.nullable(v.string())
})
export type Traffic = v.InferOutput<typeof Traffic>

export const Chart = v.object({
  /** The name of the route, query or job chosen, when it is known. */
  label: v.nullable(Label),
  // In seconds since 1970, like the start of each point.
  start: v.number(),
  step: v.number(),
  now: v.number(),
  /** What comes before these dates is no longer kept: for this screen, then for the events and their losses. */
  retained_since: v.number(),
  events_since: v.number(),
  /** Start, value, errors, and p95 when a duration was measured. A step without anything has no point. */
  points: v.array(v.tuple([v.number(), v.number(), v.number(), v.nullable(microseconds)]))
})
export type Chart = v.InferOutput<typeof Chart>

/** The counters of the live screen, since Veille started. */
export const LiveCounts = v.object({
  accepted: count,
  stored: count,
  failed: count,
  lost: count
})
export type LiveCounts = v.InferOutput<typeof LiveCounts>
