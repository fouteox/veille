import type {InferInput} from 'valibot'
import type {
  Decision,
  Exceptions,
  IssueDetails,
  Issue,
  RepeatedQueries,
  RunKind,
  Runs,
  SlowRequests
} from '#lib/api/schemas.ts'
import {LIST_LIMIT, USERS_LIMIT} from '#lib/limits.ts'
import {thresholds} from '../../protocol/v1.json' with {type: 'json'}
import {ORDER, type Detail} from './applications.ts'
import type {Source, Span} from './model.ts'
import {date, micro} from './time.ts'
import {countOf, isKept, detailsOf, lineOf, origin, result, traceId} from './trace.ts'

/** The occurrences shown on the page of an issue. */
const OCCURRENCES = 20

const isLog = ({kind}: Detail) => kind === 'log'

/** The lines before an error are masked like its message, long numbers included. */
const masked = (line: Detail): Detail => ({...line, label: line.label.replace(ORDER, '?')})

/** The users are counted up to a limit, and one more says that there are others. */
const usersOf = ({entry}: Source, hits: number) =>
  entry.signedIn === true ? Math.min(USERS_LIMIT + 1, Math.ceil(hits * 0.7)) : 0

export function issueOf(source: Source, now: number, choice?: Decision): Issue | undefined {
  const type = source.trouble
  if (!type) return undefined
  const {entry, repeated, troubled} = source
  const {failure, issue = {}} = entry
  const ever = {from: troubled.from, to: now}
  const missed = type === 'missed_task' ? source.missed() : undefined
  const [last] = missed ? [] : source.troubledRuns(ever, 1)
  const first = missed ? undefined : source.firstTrouble(now)
  if (!missed && !(last && first)) return undefined
  const hits = missed ? 1 : source.troubles(ever)
  // An exception explains itself, unlike a line of the log.
  const cause =
    failure?.error && !failure.error.name.startsWith('Log::')
      ? undefined
      : failure?.details.find(({kind, status}) => kind === 'http' && status >= 500)
  return {
    id: source.id,
    type,
    state: choice ?? issue.state ?? 'todo',
    newest_release: source.application.releases[0],
    reopened: choice === undefined && issue.reopened === true,
    entry_kind: entry.kind,
    label: entry.label,
    exception_class: failure?.error?.name ?? '',
    message: failure?.error?.message ?? '',
    stack: failure?.error?.stack ?? '',
    query: type === 'n_plus_one' ? (repeated?.label ?? '') : '',
    query_location: type === 'n_plus_one' ? (repeated?.line ?? '') : '',
    hits,
    users: usersOf(source, hits),
    first_seen: date(first?.start ?? missed?.noticed ?? now),
    last_seen: date(last?.start ?? missed?.noticed ?? now),
    first_release: first?.release ?? '',
    last_release: last?.release ?? '',
    status: last ? result(last).status : 0,
    duration_us: last ? micro(last.ms) : 0,
    repeats: type === 'n_plus_one' ? (repeated?.times ?? 0) : 0,
    limit: type === 'slow_request' ? thresholds.slow_us : type === 'n_plus_one' ? thresholds.repeats : 0,
    cause_host: cause?.label ?? '',
    cause_status: cause?.status ?? 0,
    trace_id: last ? traceId(last) : null,
    scheduled_at: missed ? date(missed.due) : null,
    next_run_at: missed ? date(missed.next) : null
  }
}

/** The last runs behind an issue, and what its last failure wrote to the log. */
export function detailsOfIssue(source: Source, issue: Issue, span: Span): InferInput<typeof IssueDetails> {
  const shown = issue.type === 'missed_task' ? [] : source.troubledRuns(span, OCCURRENCES)
  const [last] = source.troubledRuns({from: source.troubled.from, to: span.to}, 1)
  return {
    issue,
    occurrences: shown.map(run => ({
      ...origin(run),
      ...result(run),
      occurred_at: date(run.start),
      kind: source.entry.kind,
      label: source.entry.label,
      message: issue.message,
      duration_us: micro(run.ms),
      repeats: issue.repeats,
      trace_id: traceId(run)
    })),
    log:
      last?.failed === true
        ? detailsOf(last)
            .filter(isLog)
            .map(line => ({
              ...lineOf(last, masked(line)),
              whole: source.application.logs === true ? lineOf(last, line) : null
            }))
        : []
  }
}

export const exceptions = (sources: Source[], span: Span): InferInput<typeof Exceptions> =>
  sources
    .flatMap(source => {
      const error = source.entry.failure?.error
      const [last] = error ? source.troubledRuns(span, 1) : []
      if (!error || !last) return []
      const hits = source.troubles(span)
      return {
        exception_class: error.name,
        message: error.message,
        stack: error.stack,
        hits,
        users: usersOf(source, hits),
        distinct_messages: 1,
        last_seen: date(last.start),
        trace_id: traceId(last),
        issue: source.id
      }
    })
    .toSorted((a, b) => b.hits - a.hits)

export const repeatedQueries = (sources: Source[], span: Span): InferInput<typeof RepeatedQueries> =>
  sources
    .flatMap(source => {
      const [last] = source.troubledRuns(span, 1)
      const {repeated} = source
      if (!repeated || !last) return []
      const hits = source.troubles(span)
      return {
        label: source.entry.label,
        kind: source.entry.kind,
        query: repeated.label,
        query_location: repeated.line,
        entries: hits,
        median: repeated.times,
        max: repeated.times,
        total: hits * repeated.times,
        trace_id: traceId(last),
        issue: source.id
      }
    })
    .toSorted((a, b) => b.total - a.total)

export const slowRequests = (sources: Source[], span: Span): InferInput<typeof SlowRequests> =>
  sources
    .filter(({slow}) => slow)
    .flatMap(source => source.longest(span, LIST_LIMIT))
    .toSorted((a, b) => b.ms - a.ms)
    .map(run => ({
      label: run.source.entry.label,
      status: result(run).status,
      duration_us: micro(run.ms),
      occurred_at: date(run.start),
      trace_id: traceId(run)
    }))

/** The runs of a job, a command or a task. */
export function runs(source: Source, kind: RunKind, order: string | null, span: Span): InferInput<typeof Runs> {
  const list =
    order === 'longest' ? source.longest(span, LIST_LIMIT) : source.runs(span, LIST_LIMIT, order === 'errors')
  return list.filter(isKept).map(run => {
    const {count, us} = countOf(run, 'query')
    return {
      ...origin(run),
      ...result(run),
      started_at: date(run.start),
      kind,
      duration_us: micro(run.ms),
      query_count: count,
      query_us: us,
      trace_id: traceId(run)
    }
  })
}
