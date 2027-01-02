import {greatest} from 'd3-array'
import type {InferInput} from 'valibot'
import type {LogPage} from '#lib/api/schemas.ts'
import type {Detail} from './applications.ts'
import type {Source, Span} from './model.ts'
import {isKept, lineOf, linesOf, textOf, traceId} from './trace.ts'

type Line = InferInput<typeof LogPage>['lines'][number]

/** The lines of an answer, as in log/mod.rs. */
const PAGE = 100

/** Not in the middle of a number. */
const EDGE = String.raw`(?!(?<=\d)\d)`

/** Whether a text holds each of these words, in any order and whatever their case. A number is searched whole. */
function holds(words: string): (text: string) => boolean {
  const patterns = words
    .split(/\s+/)
    .map(word => word.replaceAll(/[\\^$.*+?()[\]{}|]/g, String.raw`\$&`))
    .map(word => new RegExp(EDGE + word + EDGE, 'i'))
  return text => patterns.every(pattern => pattern.test(text))
}

/** The same line in run after run, the latest first. */
function* repeated(
  line: Detail,
  source: Source,
  failed: boolean,
  span: Span,
  isFound: (text: string) => boolean
): Generator<Line, undefined> {
  for (const run of source.each(span, failed, index => isFound(textOf(line, index)))) {
    const written = lineOf(run, line)
    // The run is not there yet.
    if (written.start_us < span.to * 1e6) yield {...written, trace_id: traceId(run)}
  }
}

/** The last lines of the log that hold some words. */
export function log(sources: Source[], {from, to}: Span, query: URLSearchParams): InferInput<typeof LogPage> {
  if (sources[0]?.application.logs !== true) return {lines: [], next: null, reached_us: null, any: false}
  // Where the page before stopped.
  const before = query.get('before')
  const span = {from, to: before === null ? to : Math.min(to, Number(before) / 1e6)}
  const words = query.get('q') ?? ''
  const isFound = holds(words)
  // Only a number tells the runs of a line apart: without one, a single run says whether to read the others.
  const mayHold = (line: Detail) => /\d/.test(words) || isFound(textOf(line, 0))
  const series = sources
    .flatMap(source => [false, true].map(failed => ({source, failed})))
    .filter(isKept)
    .flatMap(run => linesOf(run).map(line => ({...run, line})))
    .filter(({line}) => line.status >= Number(query.get('level')) && mayHold(line))
    .map(({line, source, failed}) => repeated(line, source, failed, span, isFound))
  const lines: Line[] = []
  // The next line of each series: the latest of them comes first.
  const heads = series.map(one => ({one, line: one.next().value}))
  while (lines.length < PAGE) {
    const latest = greatest(heads, ({line}) => line?.start_us)
    if (!latest?.line) break
    lines.push(latest.line)
    latest.line = latest.one.next().value
  }
  return {
    lines,
    next: lines.length === PAGE ? String(lines.at(-1)?.start_us) : null,
    // Only for a search that stops on its way, which none does here.
    reached_us: null,
    any: true
  }
}
