import {m} from '#lib/paraglide/messages.js'
import type {Traffic} from './api/schemas.ts'
import {number} from './format.ts'
import {LEAST_PEAK} from './limits.ts'

/** The levels of the server, from the calmest. */
export const levels = [
  {name: m.level_calm, title: m.traffic_calm},
  {name: m.level_usual, title: m.traffic_usual},
  {name: m.level_busy, title: m.traffic_busy},
  {name: m.level_exceptional, title: m.traffic_exceptional}
] as const

const HOUR = 60
const DAY = 24 * HOUR
const WEEK = 7 * DAY
/** Below ten requests per minute, an hour is easier to count. */
const PER_MINUTE = 600

function length(minutes: number): string {
  if (minutes < HOUR) return m.length_minutes({value: minutes})
  return minutes < DAY
    ? m.length_hours({value: Math.floor(minutes / HOUR)})
    : m.length_days({value: Math.floor(minutes / DAY)})
}

interface Told {
  /** The light of the lamp, from 0, dimmed, to 3. Null: off. */
  light: number | null
  /** Null when nothing allows to judge this traffic. */
  level: number | null
  title: string
  text: string
}

/** What the lamp says. Without traffic, its reading failed. */
export function describe(traffic: Traffic | null): Told {
  if (!traffic) return {light: null, level: null, title: m.traffic_unknown(), text: m.traffic_unknown_help()}
  const {level, requests_per_hour: hourly, window_minutes: minutes, known_minutes: known, peak, silent_since} = traffic
  if (silent_since !== null)
    return {
      light: null,
      level: null,
      title: m.traffic_silent(),
      text: m.traffic_silent_help({time: m.date_minute({at: silent_since})})
    }
  if (level === null) return {light: 0, level, title: m.traffic_learning(), text: m.traffic_learning_help()}
  const byHour = Math.max(hourly, peak ?? 0) < PER_MINUTE
  const scaled = (requests: number) => (byHour ? requests : Math.round(requests / 60))
  const rate = byHour ? m.traffic_per_hour : m.traffic_per_minute
  const told = [
    hourly ? m.traffic_recent({rate: rate({count: scaled(hourly)}), minutes}) : m.traffic_recent_none({minutes})
  ]
  if (peak !== null) {
    const usual = peak === LEAST_PEAK ? m.traffic_at_most({count: scaled(peak)}) : number(scaled(peak))
    // On the first day, no whole day has been seen yet.
    told.push(known < DAY ? m.traffic_peak_so_far({rate: usual}) : m.traffic_peak({rate: usual}))
  }
  // Beyond a week, every day of the week is known.
  if (known < WEEK) told.push(m.traffic_known({length: length(known)}))
  return {light: level, level, title: levels[level].title(), text: told.join(' ')}
}
