import {timeDay} from 'd3-time'
import {DAY} from './time.ts'

/** When something happens, again and again: the same moments whoever asks, and whenever. In seconds. */
export interface Rhythm {
  /** How many times it happened before this date. */
  count: (at: number) => number
  /** The date of one of these times. The first is 1. */
  at: (index: number) => number
}

/** The waves that traffic is made of: their number each day, their strength, and where they start. */
const WAVES = [
  // The visitors sleep: the peak is in the middle of the afternoon.
  {pace: 1, strength: 0.55, start: () => 0.38},
  {pace: 1 / 7, strength: 0.08, start: () => 0.3},
  // The rest looks like chance, and is different for each seed.
  {pace: 6.3, strength: 0.08, start: (seed: number) => seed * 0.37},
  {pace: 29, strength: 0.1, start: (seed: number) => seed * 0.61},
  {pace: 190, strength: 0.1, start: (seed: number) => seed * 0.83}
]
/** Together they stay under 1, so that time never goes back. */
const drift = (day: number, seed: number) =>
  WAVES.reduce((sum, {pace, strength, start}) => {
    const turn = 2 * Math.PI
    return sum + (strength * Math.sin(turn * (pace * day - start(seed) - 0.25))) / (turn * pace)
  }, 0)

/** Midnight for the visitor, whose afternoon is the busiest. */
const midnight = () => (timeDay.floor(new Date()).getTime() / 1000) % DAY

/** Visits: more in the afternoon than at night, and never regular. */
export function visits(perDay: number, seed: number): Rhythm {
  const start = midnight()
  const progress = (at: number) => {
    const day = (at - start) / DAY
    return perDay * (day + drift(day, seed))
  }
  return {
    count: at => Math.floor(progress(at)),
    at(index) {
      let [low, high] = [start + (index / perDay - 2) * DAY, start + (index / perDay + 2) * DAY]
      // To the microsecond.
      while (high - low > 1e-6) {
        const middle = (low + high) / 2
        if (progress(middle) < index) low = middle
        else high = middle
      }
      return high
    }
  }
}

/** A schedule: every so many seconds, after midnight. */
export function schedule(every: number, after = 0): Rhythm {
  const start = midnight() + after
  return {count: at => Math.ceil((at - start) / every) - 1, at: index => index * every + start}
}
