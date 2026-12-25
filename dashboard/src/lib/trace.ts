import {has, hasFailed} from './entries.ts'
import type {TraceEvent} from './api/schemas.ts'
import {thresholds} from '../../../protocol/v1.json' with {type: 'json'}

/** An event to show. The text of a query sometimes comes from one of its earlier runs, cut or not. */
interface Shown extends TraceEvent {
  cut?: boolean
}

/** The runs of one query on one line, or a single event. */
export interface Line {
  first: Shown
  runs: Shown[]
  /** Its query is an N+1. */
  repeated: boolean
}

/** A request, a job or a command, with its queries, its outgoing requests and the log before its error. */
export interface Entry {
  id: string
  /** Null when it was not received. */
  summary: TraceEvent | null
  lines: Line[]
  /** The number of runs of each query, by key. */
  times: Map<string, number>
  start: number
  /** Its length, at least one. */
  span: number
  /** The queries received, then those the summary counts beyond. */
  received: number
  missing: number
}

const byStart = (a: TraceEvent, b: TraceEvent) => a.start_us - b.start_us

/** The runs of a query repeated enough fit on one line, in place of the first. */
function fold(details: Shown[], times: Map<string, number>): Line[] {
  // A query rejected by the database keeps a line of its own.
  const isRepeated = (detail: Shown) =>
    detail.kind === 'query' && !hasFailed(detail) && (times.get(detail.key) ?? 0) >= thresholds.repeats
  const groups = Map.groupBy(details, detail => (isRepeated(detail) ? detail.key : detail))
  return [...groups.values()].flatMap(runs => (runs[0] ? [{first: runs[0], runs, repeated: isRepeated(runs[0])}] : []))
}

function toEntry(id: string, events: TraceEvent[], text: (event: TraceEvent) => Shown): Entry {
  const summary = events.find(({flags}) => !has(flags, 'detail')) ?? null
  const details = events
    .filter(({flags}) => has(flags, 'detail'))
    .map(text)
    .toSorted(byStart)
  const queries = details.filter(({kind}) => kind === 'query')
  const times = new Map([...Map.groupBy(queries, ({key}) => key)].map(([key, runs]) => [key, runs.length]))
  // The summary also counts the queries beyond the limit of details.
  if (summary && summary.repeat_key !== null) {
    const received = times.get(summary.repeat_key)
    if (received !== undefined) times.set(summary.repeat_key, Math.max(received, summary.repeat_max))
  }
  const whole = summary ? [summary] : details
  const start = Math.min(...whole.map(event => event.start_us))
  const end = Math.max(...whole.map(event => event.start_us + event.duration_us))
  return {
    id,
    summary,
    lines: fold(details, times),
    times,
    start,
    span: Math.max(1, end - start),
    received: queries.length,
    missing: Math.max(0, (summary?.query_count ?? 0) - queries.length)
  }
}

/** A trace as entries (request, then jobs), each with its queries and outgoing requests in the order they started. */
export function entries(events: TraceEvent[]): Entry[] {
  // The text of a query is only sent with its first run.
  const model = ({kind, key}: TraceEvent) => `${kind}:${key}`
  const texts = new Map(events.filter(({label}) => label).map(event => [model(event), event]))
  const text = (event: TraceEvent): Shown => {
    const source = texts.get(model(event))
    return {...event, label: source?.label ?? '', cut: has(source?.flags ?? 0, 'cut_text')}
  }
  return [...Map.groupBy(events, ({entry_id}) => entry_id)]
    .map(([id, own]) => toEntry(id, own, text))
    .toSorted((a, b) => a.start - b.start)
}

/** What a trace is about: the request that started it, else the first job or command. */
export const foremost = (list: Entry[]): Entry | undefined =>
  list.find(({summary}) => summary?.kind === 'request') ?? list.find(({summary}) => summary) ?? list[0]
