import type {InferInput} from 'valibot'
import type {Chart, Costs, Totals} from '#lib/api/schemas.ts'
import type {Period} from '#lib/period.ts'
import type {Detail} from './applications.ts'
import {chance, spread, type Source, type Span} from './model.ts'
import {micro, spanOf} from './time.ts'
import {traceId} from './trace.ts'

// The totals of each list, and the chart above it: both add up the same runs.

const add = (numbers: number[]) => numbers.reduce((total, number) => total + number, 0)

/** The 95th percentile of what takes these durations, in milliseconds, this number of times: not the same each time. */
function p95(durations: {ms: number; hits: number}[], {from}: Span): number | null {
  const sorted = durations.filter(({hits}) => hits > 0).toSorted((a, b) => a.ms - b.ms)
  let left = add(sorted.map(({hits}) => hits)) * 0.95
  const reached = sorted.find(({hits}) => (left -= hits) <= 0)
  return reached ? micro(reached.ms * spread(0.9 + 0.1 * chance(from, 0))) : null
}

/** Up to this number, the reader can compare the figures with the runs themselves. */
const FEW = 20
/** The mean and the 95th percentile of the runs of these sources, in microseconds. */
function durationsOf(sources: Source[], span: Span): {mean: number | null; p95: number | null} {
  const counts = sources.map(source => ({ms: source.entry.ms, ...source.count(span)}))
  const hits = add(counts.map(count => count.hits))
  if (hits > FEW)
    return {
      mean: micro((add(counts.map(({ms, hits: times}) => ms * times)) / hits) * spread(0.5)),
      p95: p95(counts, span)
    }
  const all = sources.flatMap(source => source.runs(span, FEW).map(({ms}) => ms)).toSorted((a, b) => a - b)
  const longest = all[Math.ceil(all.length * 0.95) - 1]
  return longest === undefined ? {mean: null, p95: null} : {mean: micro(add(all) / all.length), p95: micro(longest)}
}

/** The latest trace of an entry, or of its runs that failed, or of the others. */
const latest = (source: Source, span: Span, failed?: boolean): string | null => {
  // Two runs in a row never fail.
  const run = source.runs(span, 2, failed).find(one => failed === undefined || one.failed === failed)
  return run ? traceId(run) : null
}

export const totals = (sources: Source[], span: Span): InferInput<typeof Totals> =>
  sources
    .map(source => {
      const {kind, label, refused = {}} = source.entry
      const {hits, failures} = source.count(span)
      const usual = durationsOf([source], span)
      const refusals = Object.entries(refused).map(([status, oneIn]) => [status, Math.floor(hits / oneIn)] as const)
      return {
        kind,
        key: String(source.id),
        label,
        hits,
        failures,
        client_errors: add(refusals.map(([, count]) => count)),
        client_errors_by_status: Object.fromEntries(refusals.filter(([, count]) => count > 0)),
        mean_us: usual.mean,
        p95_us: usual.p95,
        trace_id: latest(source, span)
      }
    })
    .filter(({hits}) => hits > 0)
    .toSorted((a, b) => b.hits - a.hits)

/** The queues, whose duration is a wait. */
export function queues(sources: Source[], span: Span): InferInput<typeof Totals> {
  const jobs = Map.groupBy(
    sources.filter(({entry}) => entry.queue !== undefined),
    ({entry}) => entry.queue ?? ''
  )
  return [...jobs].map(([label, members], index) => {
    const counts = members.map(source => ({
      ...source.count(span),
      ms: 'wait' in source.entry.when ? source.entry.when.wait : 0
    }))
    const hits = add(counts.map(count => count.hits))
    return {
      kind: 'queue',
      key: String(index + 1),
      label,
      hits,
      failures: add(counts.map(({failures}) => failures)),
      client_errors: 0,
      client_errors_by_status: {},
      mean_us: hits ? micro((add(counts.map(count => count.ms * count.hits)) / hits) * spread(0.5)) : null,
      p95_us: p95(counts, span),
      trace_id: null
    }
  })
}

interface Use {
  source: Source
  detail: Detail
  hits: number
  /** Only the runs that fail do it, or only the others. */
  failed: boolean
}

/** What the runs of this span did: their queries, or their outgoing requests. */
const uses = (sources: Source[], kind: Detail['kind'], span: Span): Use[] =>
  sources.flatMap(source => {
    const {hits, failures} = source.count(span)
    const {details, failure} = source.entry
    return [
      ...details.map(detail => ({source, detail, failed: false, hits: (hits - failures) * detail.times})),
      ...(failure?.details ?? []).map(detail => ({source, detail, failed: true, hits: failures * detail.times}))
    ].filter(use => use.detail.kind === kind && use.hits > 0)
  })
const spent = (list: Use[]) => add(list.map(({detail, hits}) => detail.ms * spread(0.5) * hits))
const durations = (list: Use[]) => list.map(({detail, hits}) => ({ms: detail.ms, hits}))

/** The queries, or the hosts of the outgoing requests, that took the most time. */
export function costs(sources: Source[], kind: Detail['kind'], span: Span, keys: string[]): InferInput<typeof Costs> {
  const all = uses(sources, kind, span)
  const byLabel = Map.groupBy(all, ({detail}) => detail.label)
  return [...byLabel]
    .map(([label, list]) => {
      const hits = add(list.map(use => use.hits))
      return {
        key: String(keys.indexOf(label) + 1),
        label,
        hits,
        failures: add(list.filter(({detail}) => detail.status >= 500).map(use => use.hits)),
        total_us: micro(spent(list)),
        overall_us: micro(spent(all)),
        mean_us: micro(spent(list) / hits),
        p95_us: p95(durations(list), span),
        trace_id: list.map(({source, failed}) => latest(source, span, failed)).find(id => id !== null) ?? null
      }
    })
    .toSorted((a, b) => b.total_us - a.total_us)
}

type Point = InferInput<typeof Chart>['points'][number]
/** What a chart shows of each of its steps: a value, the errors, and a duration. */
export type Measure = (span: Span) => [number, number, number | null]

export const runsOf =
  (sources: Source[]): Measure =>
  span => {
    const counts = sources.map(source => source.count(span))
    return [
      add(counts.map(({hits}) => hits)),
      add(counts.map(({failures}) => failures)),
      durationsOf(sources, span).p95
    ]
  }

export const troublesOf =
  (sources: Source[]): Measure =>
  span => [add(sources.map(source => source.troubles(span))), 0, null]

/** The time spent in a kind of detail, in microseconds. Only one of them has a 95th percentile that means something. */
export const timeOf =
  (sources: Source[], kind: Detail['kind'], label?: string): Measure =>
  span => {
    const list = uses(sources, kind, span).filter(({detail}) => label === undefined || detail.label === label)
    return [micro(spent(list)), 0, label === undefined ? null : p95(durations(list), span)]
  }

export function chart(measure: Measure, period: Period, now: number, label: string | null): InferInput<typeof Chart> {
  const {from, to, step} = spanOf(period, now)
  const points: Point[] = []
  for (let at = from; at <= to; at += step) {
    const [value, errors, longest] = measure({from: at, to: Math.min(at + step, to)})
    if (value) points.push([at, value, errors, longest])
  }
  return {label, start: from, step, now: Math.floor(now), retained_since: from, events_since: from, points}
}
