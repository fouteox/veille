import {m} from '#lib/paraglide/messages.js'
import {bits, levels, statuses, thresholds} from '../../../protocol/v1.json' with {type: 'json'}
import type {EventKind, TraceEvent} from './api/schemas.ts'
import {duration} from './format.ts'

export const has = (flags: number, bit: keyof typeof bits): boolean => (flags & bits[bit]) !== 0

export const kindName: Record<EventKind, () => string> = {
  request: m.kind_request,
  job: m.kind_job,
  command: m.kind_command,
  query: m.kind_query,
  http: m.kind_http,
  task: m.kind_task,
  log: m.kind_log
}

type Result = Pick<TraceEvent, 'kind' | 'status' | 'flags'>

export const hasFailed = ({status}: Pick<Result, 'status'>): boolean => status >= thresholds.failed_status

/** Failed, or went well with an error reported by the application. */
export const isRed = (result: Omit<Result, 'kind'>): boolean => hasFailed(result) || has(result.flags, 'exception')

/** Only an HTTP request has a real status. The others went well or failed, and a job can go back to its queue. */
export function outcome({kind, status, flags}: Result): string {
  if (status === statuses.error_only) return m.outcome_error_only()
  if (kind === 'request') return String(status)
  if (hasFailed({status})) {
    if (has(flags, 'requeued')) return m.outcome_retry()
    return kind === 'job' ? m.outcome_failed_for_good() : m.outcome_failed()
  }
  const well = has(flags, 'requeued') ? m.outcome_requeued() : m.outcome_succeeded()
  return has(flags, 'exception') ? m.outcome_reported({outcome: well}) : well
}

/** The name Laravel gives to a level of the log, or to the closest one below. */
export const levelName = (level: number): string =>
  Object.entries(levels).findLast(([, least]) => level >= least)?.[0] ?? 'debug'

export const answer = (status: number): string =>
  status === statuses.no_answer ? m.outcome_no_answer() : String(status)

/**
 * Laravel announces the end of a background task from another process: its duration is unknown. An error sent on its
 * own has none.
 */
export const spent = ({status, flags, duration_us}: Pick<TraceEvent, 'status' | 'flags' | 'duration_us'>): string =>
  duration(status === statuses.error_only || has(flags, 'background') ? null : duration_us)

type Origin = Pick<TraceEvent, 'attempt' | 'queue' | 'server' | 'release'>

/** The attempt and queue of a job, then the server and version of the application, without what is unknown. */
export const origin = ({attempt, queue, server, release}: Origin): string[] =>
  [
    attempt ? m.origin_attempt({attempt}) : '',
    queue && m.origin_queue({queue}),
    server,
    release && m.origin_release({release})
  ].filter(Boolean)

export const SEPARATOR = ' · '
