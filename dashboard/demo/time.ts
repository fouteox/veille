import type {Period} from '#lib/period.ts'
import type {Span} from './model.ts'

export const MINUTE = 60
export const HOUR = 60 * MINUTE
export const DAY = 24 * HOUR

/** The length of each period and of its steps, as in period.rs. */
const PERIODS: Record<Period, {length: number; step: number}> = {
  '1h': {length: HOUR, step: MINUTE},
  '24h': {length: DAY, step: 15 * MINUTE},
  '7d': {length: 7 * DAY, step: 2 * HOUR},
  '30d': {length: 30 * DAY, step: 6 * HOUR}
}

/** What a list and its chart are about: whole steps, then the current one. */
export function spanOf(period: Period, now: number): Span & {step: number} {
  const {length, step} = PERIODS[period]
  return {from: Math.floor(now / step) * step - length, to: now, step}
}

export const date = (seconds: number): string => new Date(seconds * 1000).toISOString()
/** From milliseconds to microseconds. */
export const micro = (milliseconds: number): number => Math.round(milliseconds * 1000)
