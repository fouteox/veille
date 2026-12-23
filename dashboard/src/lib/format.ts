import {m} from '#lib/paraglide/messages.js'

// The formats themselves are in the messages: each language has its own.

/** Shown in place of a value nobody knows, rather than zero. */
export const UNKNOWN = '—'

export const number = (value: number): string => m.number({value})

/** Three digits: a p95 is only known within 1%. The unit changes as soon as rounding would show 1,000. */
export function duration(us: number | null): string {
  if (us === null) return UNKNOWN
  if (us >= 999_500) return m.duration_s({value: us / 1e6})
  if (us >= 999.5) return m.duration_ms({value: us / 1000})
  return m.duration_us({value: us})
}

const LEAST_SHARE = 0.0001
/** A share of nothing does not exist. A tiny share is not rounded to zero. */
export function percent(part: number, whole: number): string {
  if (!whole) return ''
  const share = part / whole
  if (share > 0 && share < LEAST_SHARE) return m.percent_tiny({share: LEAST_SHARE})
  return share < 0.01 ? m.percent_small({share}) : m.percent({share})
}

/** The users affected. Beyond `most`, their exact number is not known. */
export const users = (count: number, most = Infinity): string =>
  count > most ? m.users_more({count: most}) : m.users({count})

const MINUTE = 60
const HOUR = 60 * MINUTE
const DAY = 24 * HOUR
/** "3m ago". A clock ahead of ours does not make the page speak of the future. */
export function ago(at: string, now: number): string {
  const seconds = (now - Date.parse(at)) / 1000
  if (seconds < MINUTE) return m.ago_now()
  if (seconds < HOUR) return m.ago_minutes({value: -Math.floor(seconds / MINUTE)})
  if (seconds < DAY) return m.ago_hours({value: -Math.floor(seconds / HOUR)})
  return m.ago_days({value: -Math.floor(seconds / DAY)})
}
