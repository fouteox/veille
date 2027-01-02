import {fallback, object, parse, type InferInput} from 'valibot'
import {
  Decision,
  IssueState,
  RunKind,
  type Applications,
  type Issue,
  type Issues,
  type LiveCounts,
  type Trace,
  type Traffic
} from '#lib/api/schemas.ts'
import {isSlowdown} from '#lib/issues.ts'
import {LEAST_PEAK} from '#lib/limits.ts'
import {FIRST_APP} from '#lib/links.ts'
import {periodOf} from '#lib/period.ts'
import {applications, type Application, type Detail} from './applications.ts'
import {chart, costs, queues, runsOf, timeOf, totals, troublesOf, type Measure} from './figures.ts'
import {detailsOfIssue, exceptions, issueOf, repeatedQueries, runs, slowRequests} from './issues.ts'
import {log} from './log.ts'
import {AGE, Source, type Span} from './model.ts'
import {DAY, HOUR, MINUTE, spanOf} from './time.ts'
import {trace} from './trace.ts'

// Answers in place of the server of Veille. Their types are those of the real answers: when these change, the check of
// the types says what the demo has to follow.

/** From this share of the usual peak, the traffic is usual, as in traffic.rs. Here, it never goes far above the peak. */
const USUAL = 0.3
/** The traffic of the moment is measured over these minutes. */
const LATELY = 20

const Choice = object({state: Decision})
/** Days since Veille started. */
const STARTED = 6

/** The number of an application, an issue or a list starts at 1. */
const numbered = (id: string | null | undefined) => Number(id) - 1

/** One of the applications. */
class Followed {
  readonly name: string
  readonly #sources: Source[] = []
  /** The texts of the queries and the hosts: each one has a number. */
  readonly #texts: string[]
  /** What the visitor chose for each issue, until the page is closed. */
  readonly #choices = new Map<number, Decision>()
  /** The fingerprints that the visitor erased. */
  readonly #forgotten = new Set<string>()

  constructor(application: Application, now: number) {
    this.name = application.name
    for (const entry of application.entries)
      this.#sources.push(new Source(application, this.#sources.length + 1, entry, this.#sources, now))
    const all = application.entries.flatMap(({details, failure}) => [...details, ...(failure?.details ?? [])])
    this.#texts = [...new Set(all.map(({label}) => label))]
  }

  issues(now: number, wanted: IssueState): Issue[] {
    return this.#sources
      .flatMap(source => this.#issue(source, now) ?? [])
      .filter(({state}) => (state === 'next_deployment' ? 'resolved' : state) === wanted)
      .toSorted((a, b) => Number(isSlowdown(a)) - Number(isSlowdown(b)) || b.first_seen.localeCompare(a.first_seen))
  }
  #issue = (source: Source, now: number) =>
    source.erased ? undefined : issueOf(source, now, this.#choices.get(source.id))

  /** Takes note of a choice. False when there is no such issue. */
  choose(id: string | undefined, state: Decision): boolean {
    const source = this.#sources[numbered(id)]
    if (source) this.#choices.set(source.id, state)
    return source !== undefined
  }

  /** False when there is no such issue. A user is only known by their traces. */
  erase([name, id = '']: string[]): boolean {
    if (name === 'users') {
      const known = !this.#forgotten.has(id)
      this.#forgotten.add(id)
      return known
    }
    const source = this.#sources[numbered(id)]
    if (!source || source.erased) return false
    source.erased = true
    return true
  }

  /** Without the entries of the erased users. */
  #trace(id: string, now: number): InferInput<typeof Trace> {
    const events = trace(this.#sources, id, now)
    const gone = new Set(events.filter(({user}) => this.#forgotten.has(user ?? '')).map(({entry_id}) => entry_id))
    return events.filter(({entry_id}) => !gone.has(entry_id))
  }

  #of = (...kinds: string[]) => this.#sources.filter(({entry}) => kinds.includes(entry.kind))

  traffic(now: number): InferInput<typeof Traffic> {
    const requests = this.#of('request')
    const [recent] = runsOf(requests)({from: now - LATELY * MINUTE, to: now})
    const hours = Array.from({length: 24}, (_, hour) => ({from: now - (hour + 2) * HOUR, to: now - (hour + 1) * HOUR}))
    const peak = Math.max(LEAST_PEAK, ...hours.map(hour => runsOf(requests)(hour)[0]))
    const hourly = (recent * HOUR) / (LATELY * MINUTE)
    return {
      todo: this.issues(now, 'todo').map(({id}) => id),
      level: hourly >= peak * USUAL ? 1 : 0,
      requests_per_hour: hourly,
      window_minutes: LATELY,
      known_minutes: (AGE * DAY) / MINUTE,
      peak,
      silent_since: null
    }
  }

  /** What a chart is about: with a key, one route, query or issue. */
  #measure(name: string, key: string | null): {of: Measure; label?: string | undefined} | undefined {
    const one = (list: Source[]) => (key === null ? list : list.filter(({id}) => String(id) === key))
    const label = this.#sources[numbered(key)]?.entry.label
    const runsNamed = (...kinds: string[]) => ({of: runsOf(one(this.#of(...kinds))), label})
    const timeNamed = (kind: Detail['kind']) => {
      const text = this.#texts[numbered(key)]
      return {of: timeOf(this.#sources, kind, text), label: text}
    }
    switch (name) {
      case 'routes':
        return runsNamed('request')
      case 'jobs':
        return runsNamed('job', 'command', 'task')
      case 'runs-job':
      case 'runs-command':
      case 'runs-task':
        return runsNamed(name.replace('runs-', ''))
      case 'queries':
        return timeNamed('query')
      case 'outgoing-requests':
        return timeNamed('http')
      case 'slow-requests':
        return {of: troublesOf(this.#sources.filter(({slow}) => slow))}
      case 'n-plus-one':
        return {of: troublesOf(this.#sources.filter(({repeated}) => repeated))}
      case 'exceptions':
        return {of: troublesOf(this.#sources.filter(({entry}) => entry.failure?.error))}
      case 'issues':
        return {of: troublesOf(one(this.#sources))}
      default:
        return undefined
    }
  }

  /** The events received between two dates. */
  events(span: Span): number {
    return this.#sources
      .map(source => source.count(span).hits * source.entry.details.reduce((total, {times}) => total + times, 1))
      .reduce((total, events) => total + events, 0)
  }

  /** What the server would answer. Undefined when it has no such address. */
  answer([name = '', id, key]: string[], query: URLSearchParams, now: number): unknown {
    const period = periodOf({searchParams: query})
    const span = spanOf(period, now)
    const sources = this.#sources
    const kept = sources.filter(source => !source.erased)
    switch (name) {
      case 'issues': {
        if (id === undefined) {
          const state = parse(fallback(IssueState, 'todo'), query.get('state'))
          return {issues: this.issues(now, state), more: false} satisfies InferInput<typeof Issues>
        }
        const source = sources[numbered(id)]
        const issue = source && this.#issue(source, now)
        return issue && detailsOfIssue(source, issue, span)
      }
      case 'log':
        return log(sources, span, query)
      case 'traces':
        return this.#trace(id ?? '', now)
      case 'runs': {
        const source = sources[numbered(key)]
        const kind = parse(RunKind, id)
        return source?.entry.kind === kind ? runs(source, kind, query.get('order'), span) : undefined
      }
      case 'charts': {
        const asked = query.get('key')
        const measure = this.#measure(id ?? '', asked)
        return measure && chart(measure.of, period, now, measure.label ?? null)
      }
      case 'traffic':
        return this.traffic(now)
      case 'routes':
        return totals(this.#of('request'), span)
      case 'jobs':
        return totals(this.#of('job', 'command', 'task'), span)
      case 'queues':
        return queues(sources, span)
      case 'queries':
        return costs(sources, 'query', span, this.#texts)
      case 'outgoing-requests':
        return costs(sources, 'http', span, this.#texts)
      case 'slow-requests':
        return slowRequests(kept, span)
      case 'n-plus-one':
        return repeatedQueries(kept, span)
      case 'exceptions':
        return exceptions(kept, span)
      // Nothing is lost here.
      case 'losses':
        return []
      default:
        return undefined
    }
  }
}

/** The API of Veille, for a page opened at this date. In seconds. */
export class Api {
  readonly #followed: Followed[]
  readonly #opened: number

  constructor(opened: number) {
    this.#opened = opened
    this.#followed = applications.map(application => new Followed(application, opened))
  }

  /** The answer to a request of the dashboard. */
  async answer(request: Request, now: number): Promise<Response> {
    const {pathname, searchParams} = new URL(request.url)
    const path = pathname.replace('/api/', '').split('/')
    const followed = this.#followed[numbered(searchParams.get('app') ?? FIRST_APP)]
    if (path[0] === 'applications') return Response.json(this.#applications(now))
    if (request.method === 'PATCH') {
      const {state} = parse(Choice, await request.json())
      return new Response(null, {status: followed?.choose(path[1], state) === true ? 204 : 404})
    }
    if (request.method === 'DELETE') return new Response(null, {status: followed?.erase(path) === true ? 204 : 404})
    const answer = followed?.answer(path, searchParams, now)
    return answer === undefined ? new Response(null, {status: 404}) : Response.json(answer)
  }

  #applications = (now: number): InferInput<typeof Applications> =>
    this.#followed.map((followed, index) => ({
      id: index + 1,
      name: followed.name,
      todo: followed.issues(now, 'todo').length,
      received: true,
      // A link to the code would lead nowhere.
      repository: null
    }))

  /** The counters of the live screen: the last events are not stored yet. */
  counts(now: number): InferInput<typeof LiveCounts> {
    const started = this.#opened - STARTED * DAY
    const until = (to: number) =>
      this.#followed.reduce((total, followed) => total + followed.events({from: started, to}), 0)
    return {accepted: until(now), stored: until(now - 0.4), failed: 0, lost: 0}
  }
}
