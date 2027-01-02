import type {ListedIssue} from '#lib/api/schemas.ts'
import {thresholds} from '../../protocol/v1.json' with {type: 'json'}
import type {Application, Detail, Entry} from './applications.ts'
import type {Rhythm} from './rhythm.ts'
import {DAY, MINUTE} from './time.ts'

/** Since when Veille follows these applications, in days. */
export const AGE = 40
/** Days between now and the last deployment. */
const DEPLOYED = 2.3

/** A number from 0 to 1 that looks like chance, and is always the same for the same moment. */
export const chance = (index: number, seed: number): number => {
  const mixed = Math.sin(index * 12.9898 + seed * 78.233) * 43_758.5453
  return mixed - Math.floor(mixed)
}

/** The durations go from 0.75 to 1.35 times the usual one: this is the one that this share of the runs stays under. */
export const spread = (share: number): number => 0.75 + 0.6 * share

/** A part of time, in seconds since 1970: from the first date, before the second. */
export interface Span {
  from: number
  to: number
}

/** One request, job, command or task. */
export interface Run {
  source: Source
  index: number
  /** In seconds. */
  start: number
  failed: boolean
  /** Its duration compared with the usual one, then in milliseconds. */
  scale: number
  ms: number
  /** In the queue, in milliseconds. */
  waited: number
  server: string
  release: string
}

/** The first of a series that may be long. */
function first<Item>(limit: number, series: Iterable<Item>): Item[] {
  const found: Item[] = []
  for (const item of series) if (found.push(item) === limit) break
  return found
}

/** An entry of an application, and everything that it ever did. */
export class Source {
  readonly id: number
  readonly application: Application
  readonly entry: Entry
  /** The request that queues it. */
  readonly parent: Source | undefined
  readonly #rhythm: Rhythm
  readonly #now: number

  constructor(application: Application, id: number, entry: Entry, others: Source[], now: number) {
    this.id = id
    this.entry = entry
    this.application = application
    this.#now = now
    const {when, missed = false} = entry
    if ('count' in when) {
      const last = when.count(now) - 1
      this.#rhythm = missed ? {...when, count: at => Math.min(last, when.count(at))} : when
    } else {
      this.parent = others.find(({entry: {label}}) => label === when.after)
      if (!this.parent) throw new Error(`Nothing queues ${entry.label}`)
      this.#rhythm = this.parent.#rhythm
    }
  }

  get slow(): boolean {
    return this.entry.kind === 'request' && this.entry.ms * spread(0) * 1000 >= thresholds.slow_us
  }
  get repeated(): Detail | undefined {
    return this.entry.details.find(({times}) => times >= thresholds.repeats)
  }

  /** Whether the visitor erased its issue. */
  erased = false

  /** What is wrong with it. In these applications, it is one thing at most. */
  get trouble(): ListedIssue['type'] | undefined {
    const {failure, missed} = this.entry
    if (failure) return failure.error ? 'exception' : 'failure'
    if (missed === true) return 'missed_task'
    if (this.slow) return 'slow_request'
    return this.repeated && 'n_plus_one'
  }

  /** Between two dates, how many runs, and how many of them failed. */
  count(span: Span): {hits: number; failures: number} {
    const hits = this.#rhythm.count(span.to) - this.#rhythm.count(span.from)
    // A request that fails queues nothing.
    return {hits: hits - (this.parent?.count(span).failures ?? 0), failures: this.#failures(span)}
  }

  #failures(span: Span): number {
    const {failure} = this.entry
    if (!failure) return 0
    const {from, to} = this.#whileTroubled(span)
    return this.#turns(to) - this.#turns(from)
  }
  /** How many times its turn to fail came before this date. */
  #turns = (at: number) => Math.floor((this.#rhythm.count(at) + this.#shift) / (this.entry.failure?.oneIn ?? 1))
  /**
   * A request that fails queues nothing: the turns of its job come one run earlier. They are then never the same, as long
   * as both numbers have a common divisor, such as 5 for 40 and 95.
   */
  get #shift(): number {
    return this.parent ? 1 : 0
  }

  /** The dates between which its issue happens. */
  get troubled(): Span {
    const {failure} = this.entry
    return {
      from: this.#now - (failure?.since ?? AGE) * DAY,
      to: failure?.until === undefined ? Infinity : this.#now - failure.until * DAY
    }
  }

  /** How many times its issue happened between two dates. */
  troubles(span: Span): number {
    const {failure, missed} = this.entry
    // Nothing ran.
    if (missed === true) return 0
    const {hits, failures} = this.count(this.#whileTroubled(span))
    return failure ? failures : hits
  }
  /** The last of these runs, the latest first. */
  troubledRuns(span: Span, limit: number): Run[] {
    return this.runs(this.#whileTroubled(span), limit, this.entry.failure !== undefined)
  }
  #whileTroubled({from, to}: Span): Span {
    const troubled = this.troubled
    const start = Math.max(from, troubled.from)
    return {from: start, to: Math.max(start, Math.min(to, troubled.to))}
  }

  /** The first time that its issue happened, before this date. */
  firstTrouble(to: number): Run | undefined {
    const {from} = this.troubled
    const {failure} = this.entry
    const run = this.run(failure ? (this.#turns(from) + 1) * failure.oneIn - this.#shift : this.#rhythm.count(from) + 1)
    return run.start <= to ? run : undefined
  }

  /** The run that the scheduler missed: when it was due, when Veille noticed it, and when the next one comes. */
  missed(): {due: number; noticed: number; next: number} {
    const last = this.#rhythm.count(this.#now)
    const [due, next] = [this.#rhythm.at(last + 1), this.#rhythm.at(last + 2)]
    return {due, noticed: Math.min(this.#now, due + 5 * MINUTE), next}
  }

  /** The last runs between two dates, the latest first. */
  runs(span: Span, limit: number, onlyFailed = false): Run[] {
    return first(limit, this.#existing(onlyFailed ? this.#failing(span) : this.#indexes(span), span.to))
  }
  /** The runs that fail, or the others, the latest first. `isWanted` spares the date of the rest, which takes time. */
  *each(span: Span, failed: boolean, isWanted: (index: number) => boolean): Generator<Run> {
    const indexes = failed ? this.#failing(span) : this.#indexes(span)
    for (const run of this.#existing(indexes, span.to, isWanted)) if (run.failed === failed) yield run
  }
  /** The longest runs between two dates, the longest first. */
  longest(span: Span, limit: number): Run[] {
    const indexes = [...this.#indexes(span)]
    // Twenty times too many: sorting all of them takes time, and some may not exist.
    const least = 1 - (20 * limit) / indexes.length
    const shares = indexes.map(index => ({index, share: chance(index, this.id)})).filter(({share}) => share >= least)
    const sorted = shares.toSorted((a, b) => b.share - a.share).map(({index}) => index)
    return first(limit, this.#existing(sorted, span.to))
  }

  /** The numbers of the runs between two dates, the latest first. */
  *#indexes({from, to}: Span, last = this.#rhythm.count(to), step = 1): Generator<number> {
    const oldest = this.#rhythm.count(from)
    for (let index = last; index > oldest; index -= step) yield index
  }
  /** The numbers of those that fail. */
  *#failing(span: Span): Generator<number> {
    const {failure} = this.entry
    if (!failure) return
    const troubled = this.#whileTroubled(span)
    yield* this.#indexes(troubled, this.#turns(troubled.to) * failure.oneIn - this.#shift, failure.oneIn)
  }
  /** These runs. A request that fails queues nothing, and its job may still wait. */
  *#existing(indexes: Iterable<number>, to: number, isWanted?: (index: number) => boolean): Generator<Run> {
    for (const index of indexes) {
      if (isWanted?.(index) === false) continue
      const run = this.run(index)
      if (run.start <= to && this.parent?.run(index).failed !== true) yield run
    }
  }

  /** Whether Veille has seen this run, and still keeps it. */
  keeps(index: number, now: number): boolean {
    return index > this.#rhythm.count(this.#now - AGE * DAY) && index <= this.#rhythm.count(now)
  }

  run(index: number): Run {
    const {entry, parent} = this
    const {servers, releases} = this.application
    const {from, to} = this.troubled
    const scale = spread(chance(index, this.id))
    const waited = 'wait' in entry.when ? entry.when.wait * spread(chance(index, this.id + 0.5)) : 0
    const turn = this.#rhythm.at(index)
    const start = parent ? turn + (parent.run(index).ms + waited) / 1000 : turn
    return {
      source: this,
      index,
      start,
      failed:
        entry.failure !== undefined && (index + this.#shift) % entry.failure.oneIn === 0 && turn >= from && turn < to,
      scale,
      ms: entry.ms * scale,
      waited,
      server: servers[Math.floor(chance(index, this.id + 0.25) * servers.length)] ?? '',
      release: releases[start < this.#now - DEPLOYED * DAY ? 1 : 0]
    }
  }
}
