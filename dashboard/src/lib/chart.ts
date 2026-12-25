import {nice} from 'd3-array'
import {timeDay, timeHour, timeMinute, timeMonday, type CountableTimeInterval, type TimeInterval} from 'd3-time'
import {m} from '#lib/paraglide/messages.js'
import type {Chart} from './api/schemas.ts'
import type {Period} from './period.ts'

/** The API counts in seconds, JavaScript in milliseconds. */
export const instant = (seconds: number): Date => new Date(seconds * 1000)

interface Step {
  value: number
  errors: number
  p95: number | null
}

/** One entry per step, the current one included. The API leaves out the steps where nothing happened. */
export function steps({start, step, now, points}: Chart): Step[] {
  const list = Array.from({length: Math.floor((now - start) / step) + 1}, (): Step => ({
    value: 0,
    errors: 0,
    p95: null
  }))
  for (const [at, value, errors, p95] of points) list[(at - start) / step] = {value, errors, p95}
  return list
}

/** The top of a scale: a round number, at least equal to the largest value. */
export const ceiling = (values: (number | null)[]): number => nice(0, Math.max(1, ...values.map(Number)), 1)[1]

const MINUTE = 60e6
/** The same for durations, which are read in minutes, then in hours. */
export function longest(values: (number | null)[]): number {
  const most = Math.max(...values.map(Number))
  const unit = [60 * MINUTE, MINUTE].find(length => most > length) ?? 1
  return ceiling([most / unit]) * unit
}

// d3 follows the clock of the browser: an hour skipped or repeated when the clocks change keeps its marks.
const every = (interval: CountableTimeInterval, count: number): TimeInterval => interval.every(count) ?? interval
const intervals: Record<Period, TimeInterval> = {
  '1h': every(timeMinute, 10),
  '24h': every(timeHour, 4),
  '7d': timeDay,
  '30d': timeMonday
}
/** A mark closer to an edge, in percent of the width, would be cut there. */
const EDGE = 5.5

interface Mark {
  /** In percent of the width. */
  x: number
  text: string
}

/** The marks of the time axis: the hour, or the date when a day starts. */
export function marks({start, step, now}: Chart, period: Period): Mark[] {
  const end = start + (Math.floor((now - start) / step) + 1) * step
  return intervals[period]
    .range(instant(start), instant(end))
    .map(at => ({
      x: ((at.getTime() / 1000 - start) / (end - start)) * 100,
      text: at.getTime() === timeDay.floor(at).getTime() ? m.date_day({at}) : m.date_time({at})
    }))
    .filter(({x}) => x > EDGE && x < 100 - EDGE)
}

/** What the chosen period no longer holds, or never held. `runs`: the list below shows runs. */
export function gap({start, retained_since, events_since}: Chart, runs = false): string {
  const date = (seconds: number) => m.date_minute({at: instant(seconds)})
  if (runs && events_since > start) return m.chart_kept_runs({date: date(events_since)})
  if (retained_since > start) return m.chart_kept({date: date(retained_since)})
  if (events_since > start) return m.chart_kept_losses({date: date(events_since)})
  return ''
}
