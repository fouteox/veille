import {m} from '#lib/paraglide/messages.js'

// The formats themselves are in the messages: each language has its own.

/** Shown in place of a value nobody knows, rather than zero. */
export const UNKNOWN = '—'

const MINUTE = 60
const HOUR = 60 * MINUTE
const DAY = 24 * HOUR
/** The packages stop there, and a longer run has this exact duration. In microseconds. */
const LONGEST = 2 ** 32 - 1

export const number = (value: number): string => m.number({value})

/** Three digits: a p95 is only known within 1%. The unit changes as soon as rounding would show 1,000, or 60. */
export function duration(us: number | null): string {
  if (us === null) return UNKNOWN
  if (us === LONGEST) return m.duration_longest()
  const seconds = Math.round(us / 1e6)
  const minutes = Math.round(us / 1e6 / MINUTE)
  if (seconds >= HOUR) return m.duration_h({hours: Math.floor(minutes / 60), minutes: minutes % 60})
  if (us >= 59_950_000) return m.duration_min({minutes: Math.floor(seconds / MINUTE), seconds: seconds % MINUTE})
  if (us >= 999_500) return m.duration_s({value: us / 1e6})
  if (us >= 999.5) return m.duration_ms({value: us / 1000})
  return m.duration_us({value: us})
}

const LEAST_SHARE = 0.0001
/** A tiny share is not rounded to zero. */
export function percent(part: number, whole: number): string {
  const share = whole && part / whole
  if (share > 0 && share < LEAST_SHARE) return m.percent_tiny({share: LEAST_SHARE})
  return share < 0.01 ? m.percent_small({share}) : m.percent({share})
}

/** The users affected. Beyond `most`, their exact number is not known. */
export const users = (count: number, most = Infinity): string =>
  count > most ? m.users_more({count: most}) : m.users({count})

/** "3m ago". A clock ahead of ours does not make the page speak of the future. */
export function ago(at: string, now: number): string {
  const seconds = (now - Date.parse(at)) / 1000
  if (seconds < MINUTE) return m.ago_now()
  if (seconds < HOUR) return m.ago_minutes({value: -Math.floor(seconds / MINUTE)})
  if (seconds < DAY) return m.ago_hours({value: -Math.floor(seconds / HOUR)})
  return m.ago_days({value: -Math.floor(seconds / DAY)})
}
