import * as v from 'valibot'
import {advice} from '#lib/api/advice.ts'
import {LiveCounts} from '#lib/api/schemas.ts'

/** Seconds on the chart. */
const WINDOW = 60
/** The server gives a sign of life every two seconds. In seconds. */
const SILENCE = 5

type Connection = 'connecting' | 'online' | 'lost' | 'refused'

/** The counters the server streams. The browser itself reconnects after a cut, but neither after a refusal nor a silence. */
export class Feed {
  counts = $state.raw<LiveCounts>()
  connection = $state<Connection>('connecting')
  /** What makes a new try useless: an answer of another version. */
  failure = $state('')
  /** The events received in each of the last seconds. */
  seconds = $state.raw<number[]>([])

  #source: EventSource | undefined
  #timer: ReturnType<typeof setInterval> | undefined
  #quiet = 0
  #received = 0

  start(): void {
    this.seconds = Array.from({length: WINDOW}, () => 0)
    this.#received = 0
    this.failure = ''
    this.#connect()
    this.#timer = setInterval(() => this.#tick(), 1000)
  }

  stop(): void {
    this.#source?.close()
    clearInterval(this.#timer)
  }

  #connect(): void {
    this.#source?.close()
    const source = new EventSource('/api/live')
    this.#source = source
    this.#quiet = 0
    // What arrived before this connection belongs to no second of the chart.
    let before: number | undefined
    const alive = () => {
      this.#quiet = 0
      this.connection = 'online'
    }
    // The browser may also have reconnected after a restart of the server, whose counters start again.
    source.addEventListener('open', () => {
      before = undefined
    })
    source.addEventListener('pulse', alive)
    source.addEventListener('message', ({data}: MessageEvent<string>) => {
      try {
        const counts = v.parse(LiveCounts, JSON.parse(data))
        this.counts = counts
        alive()
        this.#received += counts.accepted - (before ?? counts.accepted)
        before = counts.accepted
      } catch (cause) {
        this.failure = advice(cause)
        this.stop()
      }
    })
    source.addEventListener('error', () => {
      // After a mere cut, the browser is still trying.
      if (source.readyState === EventSource.CLOSED) this.connection = 'refused'
      else this.#lose()
    })
  }

  #lose(): void {
    this.connection = this.counts ? 'lost' : 'connecting'
  }

  #tick(): void {
    this.seconds = [...this.seconds.slice(1), this.#received]
    this.#received = 0
    this.#quiet += 1
    if (this.#quiet < SILENCE) return
    if (this.connection === 'online') this.#lose()
    this.#connect()
  }
}
