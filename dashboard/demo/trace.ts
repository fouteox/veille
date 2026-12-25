import type {InferInput} from 'valibot'
import type {Occurrence, Trace, TraceEvent} from '#lib/api/schemas.ts'
import {event} from '#lib/testing.ts'
import {bits, thresholds} from '../../protocol/v1.json' with {type: 'json'}
import type {Detail} from './applications.ts'
import type {Run, Source} from './model.ts'
import {micro} from './time.ts'

/** The number of a trace tells which request, job, command or task started it, and which of its runs: nothing else is kept. */
const SOURCES = 100
export const traceId = ({source, index}: Run): string => String(index * SOURCES + (source.parent ?? source).id)

/** The run that a trace starts with. */
function firstRun(sources: Source[], id: string, now: number): Run | undefined {
  const index = Math.floor(Number(id) / SOURCES)
  const source = sources.find(other => other.id === Number(id) % SOURCES)
  return source?.keeps(index, now) === true ? source.run(index) : undefined
}

/** The status and the flags of a run, as its package reports them. */
export function result({source: {entry}, failed}: Run): {status: number; flags: number} {
  const {status = 200, failure} = entry
  if (!failed) return {status, flags: bits.kept}
  return {status: failure?.status ?? 500, flags: bits.kept | (failure?.error ? bits.exception : 0)}
}

/** Where a run comes from. */
type Origin = Pick<Occurrence, 'attempt' | 'waited_us' | 'queue' | 'server' | 'release'>
export const origin = ({source: {entry}, waited, server, release}: Run): Origin => ({
  attempt: entry.queue === undefined ? 0 : 1,
  waited_us: micro(waited),
  queue: entry.queue ?? '',
  server,
  release
})

export const detailsOf = ({source: {entry}, failed}: Run): Detail[] =>
  failed ? (entry.failure?.details ?? []) : entry.details

export const countOf = (run: Run, kind: Detail['kind']): {count: number; us: number} => {
  const details = detailsOf(run).filter(detail => detail.kind === kind)
  return {
    count: details.reduce((total, {times}) => total + times, 0),
    us: micro(details.reduce((total, {times, ms}) => total + times * ms, 0) * run.scale)
  }
}

/** A run, then each of its queries, outgoing requests and lines of log. */
function eventsOf(run: Run): TraceEvent[] {
  const {source, index, scale, ms} = run
  const {kind, label, failure, signedIn} = source.entry
  const error = run.failed ? failure?.error : undefined
  const [queries, calls] = [countOf(run, 'query'), countOf(run, 'http')]
  const repeated = detailsOf(run).find(({times}) => times >= thresholds.repeats)
  const start_us = Math.round(run.start * 1e6)
  const entry_id = String(source.id)
  const summary: TraceEvent = {
    ...origin(run),
    ...result(run),
    entry_id,
    start_us,
    kind,
    key: entry_id,
    duration_us: micro(ms),
    query_count: queries.count,
    query_us: queries.us,
    repeat_max: repeated?.times ?? 0,
    repeat_key: repeated?.label ?? null,
    http_count: calls.count,
    http_us: calls.us,
    // An opaque number, as the package makes it.
    user: signedIn === true ? (index * 0x9e3779b97f4a7).toString(16).slice(0, 16) : null,
    exception_class: error?.name ?? '',
    label,
    message: error?.message ?? '',
    stack: error?.stack ?? ''
  }
  const details = detailsOf(run).flatMap(detail =>
    Array.from({length: detail.times}, (_, turn) =>
      event({
        entry_id,
        start_us: start_us + micro((detail.after + turn * detail.ms) * scale),
        kind: detail.kind,
        key: detail.label,
        status: detail.status,
        duration_us: micro(detail.ms * scale),
        flags: bits.kept | bits.detail,
        label: detail.label
      })
    )
  )
  return [summary, ...details]
}

export function trace(sources: Source[], id: string, now: number): InferInput<typeof Trace> {
  const run = firstRun(sources, id, now)
  if (!run) return []
  const jobs = run.failed ? [] : sources.filter(({parent}) => parent === run.source).map(job => job.run(run.index))
  // A job may still wait in its queue.
  return [run, ...jobs].filter(({start}) => start <= now).flatMap(eventsOf)
}
