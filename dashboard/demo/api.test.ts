import {readFileSync} from 'node:fs'
import {expect, test} from 'vite-plus/test'
import * as v from 'valibot'
import {
  Applications,
  Chart,
  Costs,
  Exceptions,
  IssueDetails,
  Issues,
  LogPage,
  RepeatedQueries,
  Runs,
  SlowRequests,
  Totals,
  Trace,
  Traffic
} from '#lib/api/schemas.ts'
import {Api} from './api.ts'
import {applications} from './applications.ts'
import {DAY, HOUR, MINUTE, spanOf} from './time.ts'
import {PERIODS} from '#lib/period.ts'

const NOW = Date.UTC(2026, 11, 22, 15) / 1000
const api = new Api(NOW)
const ask = (path: string, init?: RequestInit) => api.answer(new Request(`https://veille.test/api/${path}`, init), NOW)
const read = async <Schema extends v.GenericSchema>(schema: Schema, path: string): Promise<v.InferOutput<Schema>> =>
  v.parse(schema, await (await ask(path)).json())

const APPS = applications.map((_, index) => String(index + 1))
const add = (numbers: number[]) => numbers.reduce((total, number) => total + number, 0)

test('a list and its chart count the same runs, over each period', async () => {
  for (const app of APPS)
    for (const period of ['1h', '24h', '7d', '30d'])
      for (const list of ['routes', 'jobs']) {
        const rows = await read(Totals, `${list}?app=${app}&period=${period}`)
        const {points} = await read(Chart, `charts/${list}?app=${app}&period=${period}`)
        const at = `${list} ${app} ${period}`
        expect(add(points.map(([, value]) => value)), at).toBe(add(rows.map(({hits}) => hits)))
        expect(add(points.map(([, , errors]) => errors)), at).toBe(add(rows.map(({failures}) => failures)))
      }
})

test('every line of every list leads somewhere', async () => {
  for (const app of APPS) {
    const about = `app=${app}&period=30d`
    const lists = {
      routes: await read(Totals, `routes?${about}`),
      jobs: await read(Totals, `jobs?${about}`),
      queries: await read(Costs, `queries?${about}`),
      'outgoing-requests': await read(Costs, `outgoing-requests?${about}`)
    }
    const runs = await Promise.all(lists.jobs.map(({kind, key}) => read(Runs, `runs/${kind}/${key}?${about}`)))
    const slow = await read(SlowRequests, `slow-requests?${about}`)
    const repeated = await read(RepeatedQueries, `n-plus-one?${about}`)
    const errors = await read(Exceptions, `exceptions?${about}`)
    const rows = [...Object.values(lists), ...runs, slow, repeated, errors].flat()
    const traces = new Set(rows.map(({trace_id}) => trace_id))
    expect(traces.size).toBeGreaterThan(100)
    for (const trace of traces)
      expect((await read(Trace, `traces/${trace}?${about}`)).length, `${trace}`).toBeGreaterThan(0)
    for (const {kind, key, label, hits} of [
      ...lists.routes.map(row => ({...row, kind: 'routes'})),
      ...lists.jobs.map(row => ({...row, kind: `runs-${row.kind}`}))
    ]) {
      const chart = await read(Chart, `charts/${kind}?${about}&key=${key}`)
      expect(chart.label).toBe(label)
      expect(add(chart.points.map(([, value]) => value))).toBe(hits)
    }
    for (const list of ['queries', 'outgoing-requests'] as const)
      for (const {key, label, total_us} of lists[list]) {
        const chart = await read(Chart, `charts/${list}?${about}&key=${key}`)
        expect(chart.label).toBe(label)
        expect(add(chart.points.map(([, value]) => value)) / total_us).toBeCloseTo(1, 2)
      }
  }
})

test('the shares of the queries make a whole', async () => {
  const rows = await read(Costs, 'queries?period=7d')
  expect(rows.length).toBeGreaterThan(10)
  expect(add(rows.map(({total_us}) => total_us)) / (rows[0]?.overall_us ?? 0)).toBeCloseTo(1, 5)
})

test('an issue leads to a trace that shows it', async () => {
  for (const [index, {name}] of applications.entries()) {
    const app = `app=${index + 1}`
    const {issues} = await read(Issues, `issues?${app}`)
    expect(issues.length, name).toBeGreaterThan(1)
    for (const issue of issues.filter(({trace_id}) => trace_id !== null)) {
      const {occurrences, log} = await read(IssueDetails, `issues/${issue.id}?${app}&period=7d`)
      expect(occurrences[0]).toMatchObject({trace_id: issue.trace_id, message: issue.message})
      const events = await read(Trace, `traces/${issue.trace_id}?${app}`)
      const summary = events.find(({label}) => label === issue.label)
      const {exception_class, status, id, type} = issue
      expect(summary, name).toMatchObject({exception_class, status, repeat_max: issue.repeats, issues: [{id, type}]})
      const lines = events.filter(({kind, entry_id}) => kind === 'log' && entry_id === summary?.entry_id)
      const written = lines.map(({label, start_us}) => ({message: label, start_us}))
      const isError = type === 'exception' || type === 'failure'
      // The issue has the lines that came with its error, whose long numbers are masked. The whole log keeps the numbers,
      // and ends with the error itself.
      const before = exception_class && !index ? written.slice(0, -1) : written
      expect(log.map(({message, start_us}) => ({message, start_us}))).toEqual(
        isError ? before.map(line => ({...line, message: line.message.replace(/\d{5,}/, '?')})) : []
      )
      expect(log.map(({whole}) => whole?.message)).toEqual(
        isError ? before.map(({message}) => (index ? undefined : message)) : []
      )
      if (exception_class && !index) expect(written.at(-1)?.message).toBe(issue.message)
      expect(written).toEqual(written.toSorted((a, b) => a.start_us - b.start_us))
    }
  }
})

test('a run that went well has no trace of the failures of the others', async () => {
  for (const app of APPS)
    for (const list of ['routes', 'jobs'])
      for (const {trace_id} of await read(Totals, `${list}?app=${app}&period=7d`)) {
        const events = await read(Trace, `traces/${trace_id}?app=${app}`)
        if (events.some(({status, kind}) => status >= 500 && kind !== 'log')) continue
        expect(events.filter(({kind, status}) => kind === 'log' && status >= 400)).toEqual([])
        const types = events.flatMap(({issues}) => issues.map(({type}) => type))
        expect(types.filter(type => type !== 'slow_request' && type !== 'n_plus_one')).toEqual([])
      }
})

test('a job is found in the trace of the request that queued it', async () => {
  const jobs = await read(Totals, 'jobs')
  const job = jobs.find(({kind}) => kind === 'job')
  const [run] = await read(Runs, `runs/job/${job?.key}`)
  const [request, ...others] = await read(Trace, `traces/${run?.trace_id}`)
  expect(request).toMatchObject({kind: 'request', label: 'POST /checkout'})
  expect(others.find(({label}) => label === job?.label)?.start_us).toBeGreaterThan(request?.start_us ?? Infinity)
})

test('a choice moves an issue, in its application only', async () => {
  const todo = async () => (await read(Applications, 'applications')).map(application => application.todo)
  const before = await todo()
  const [issue] = (await read(Issues, 'issues')).issues
  const choose = (state: string) => ask(`issues/${issue?.id}`, {method: 'PATCH', body: JSON.stringify({state})})
  expect((await choose('resolved')).status).toBe(204)
  expect(await todo()).toEqual(before.map((count, index) => (index ? count : count - 1)))
  expect((await read(Traffic, 'traffic')).todo).not.toContain(issue?.id)
  expect((await read(Issues, 'issues?state=resolved')).issues.map(({id}) => id)).toContain(issue?.id)
  await choose('next_deployment')
  expect((await read(Issues, 'issues?state=resolved')).issues[0]).toMatchObject({state: 'next_deployment'})
  await choose('todo')
  expect(await todo()).toEqual(before)
})

test('an erased issue leaves every list, in its application only', async () => {
  const fresh = new Api(NOW)
  const answer = (path: string, init?: RequestInit) =>
    fresh.answer(new Request(`https://veille.test/api/${path}`, init), NOW)
  const listed = async (app: string) => v.parse(Issues, await (await answer(`issues?app=${app}`)).json()).issues
  const [erased, ...others] = await listed('1')
  const elsewhere = await listed('2')
  const trace = `traces/${erased?.trace_id}?app=1`
  expect(await (await answer(trace)).json()).not.toEqual([])
  const erase = () => answer(`issues/${erased?.id}`, {method: 'DELETE'})
  expect((await erase()).status).toBe(204)
  expect(await listed('1')).toEqual(others)
  expect(await listed('2')).toEqual(elsewhere)
  expect((await answer(`issues/${erased?.id}`)).status).toBe(404)
  const exceptions = v.parse(Exceptions, await (await answer('exceptions')).json())
  expect(exceptions.map(({issue}) => issue)).not.toContain(erased?.id)
  expect((await erase()).status).toBe(404)
  expect(await (await answer(trace)).json()).toEqual([])
})

test('an erased user leaves their trace', async () => {
  const fresh = new Api(NOW)
  const answer = (path: string, init?: RequestInit) =>
    fresh.answer(new Request(`https://veille.test/api/${path}`, init), NOW)
  const [request] = v.parse(SlowRequests, await (await answer('slow-requests')).json())
  const path = `traces/${request?.trace_id}`
  const users = async () => v.parse(Trace, await (await answer(path)).json()).flatMap(({user}) => user ?? [])
  const [user] = await users()
  expect(user).toMatch(/^[0-9a-f]+$/)
  const erase = () => answer(`users/${user}`, {method: 'DELETE'})
  expect((await erase()).status).toBe(204)
  expect(await users()).toEqual([])
  expect((await erase()).status).toBe(404)
})

test('an error and a repeated query lead to their issue', async () => {
  for (const app of APPS) {
    const lists = [
      ...(await read(Exceptions, `exceptions?app=${app}`)),
      ...(await read(RepeatedQueries, `n-plus-one?app=${app}`))
    ]
    for (const {issue, trace_id} of lists)
      expect((await read(IssueDetails, `issues/${issue}?app=${app}`)).issue.trace_id).toBe(trace_id)
  }
})

test('an unknown address has no answer', async () => {
  const unknown = ['nothing', 'issues/99', 'issues/1x', 'runs/job/99', 'charts/nothing', 'issues?app=5']
  for (const path of unknown) expect((await ask(path)).status, path).toBe(404)
})

test('the live counters only go up, and what is stored was received', () => {
  const later = [0, 0.5, 60, 3600].map(seconds => api.counts(NOW + seconds))
  for (const {accepted, stored} of later) expect(stored).toBeLessThanOrEqual(accepted)
  const received = later.map(({accepted}) => accepted)
  expect(received).toEqual(received.toSorted((a, b) => a - b))
})

test('nothing shown belongs to anyone: the hosts are reserved for examples, and the values are masked', () => {
  const all = applications.flatMap(({entries}) => entries)
  for (const {kind, label} of all.flatMap(({details, failure}) => [...details, ...(failure?.details ?? [])]))
    if (kind === 'http') expect(label).toMatch(/^[a-z]+\.example$/)
    else if (kind === 'query') expect(label).not.toMatch(/'|\$\d|= \d/)
})

const every = async <Row>(about: (app: string) => Promise<Row[]>) => (await Promise.all(APPS.map(about))).flat()
const value = async (path: string) => add((await read(Chart, path)).points.map(([, count]) => count))

test('the chart of a trouble counts what its list does', async () => {
  for (const app of APPS) {
    const about = `app=${app}&period=7d`
    const errors = await read(Exceptions, `exceptions?${about}`)
    expect(await value(`charts/exceptions?${about}`), app).toBe(add(errors.map(({hits}) => hits)))
    const repeated = await read(RepeatedQueries, `n-plus-one?${about}`)
    expect(await value(`charts/n-plus-one?${about}`), app).toBe(add(repeated.map(({entries}) => entries)))
    for (const {id, label} of (await read(Issues, `issues?${about}`)).issues) {
      const {occurrences} = await read(IssueDetails, `issues/${id}?${about}`)
      expect(Math.min(20, await value(`charts/issues?${about}&key=${id}`)), label).toBe(occurrences.length)
    }
  }
})

test('every kind of issue has its example, with what explains it', async () => {
  const issues = await every(async app => (await read(Issues, `issues?app=${app}`)).issues)
  const of = (type: string) => issues.find(issue => issue.type === type)
  expect(of('failure')).toMatchObject({status: 502, cause_host: 'payments.example', cause_status: 503})
  // What was only written to the log does not hide the call that failed, unlike an exception.
  const logged = issues.find(({exception_class}) => exception_class.startsWith('Log::'))
  expect(logged).toMatchObject({type: 'exception', cause_host: 'antivirus.example'})
  expect(of('failure')?.last_release).toBe(of('failure')?.newest_release)
  expect(of('slow_request')).toMatchObject({limit: 1_000_000})
  expect(of('n_plus_one')).toMatchObject({limit: 5})
  expect(of('n_plus_one')?.query_location).toMatch(/:\d+$/)
  expect(of('exception')?.users).toBeGreaterThan(0)
  expect(issues.some(({reopened}) => reopened)).toBe(true)
  const missed = of('missed_task')
  expect(Date.parse(missed?.scheduled_at ?? '')).toBeLessThan(Date.parse(missed?.last_seen ?? ''))
  expect(Date.parse(missed?.next_run_at ?? '')).toBeGreaterThan(NOW * 1000)
})

test('each list starts with what matters most', async () => {
  const descending = (numbers: number[]) => expect(numbers).toEqual(numbers.toSorted((a, b) => b - a))
  descending((await read(Totals, 'routes')).map(({hits}) => hits))
  descending((await read(Costs, 'queries')).map(({total_us}) => total_us))
  descending((await read(RepeatedQueries, 'n-plus-one')).map(({total}) => total))
  descending((await read(SlowRequests, 'slow-requests')).map(({duration_us}) => duration_us))
  const [job] = (await read(Totals, 'jobs?period=30d')).filter(({failures}) => failures > 0)
  descending((await read(Runs, `runs/${job?.kind}/${job?.key}?order=longest`)).map(({duration_us}) => duration_us))
  const failed = await read(Runs, `runs/${job?.kind}/${job?.key}?order=errors&period=30d`)
  expect(failed.every(({status}) => status >= 500)).toBe(true)
})

test('the usual duration is below the 95th percentile, and a queue has the runs of its jobs', async () => {
  for (const {mean_us, p95_us} of await read(Totals, 'routes')) expect(p95_us).toBeGreaterThan(mean_us ?? Infinity)
  const jobs = (await read(Totals, 'jobs')).filter(({kind}) => kind === 'job')
  const queues = await read(Totals, 'queues')
  expect(add(queues.map(({hits}) => hits))).toBe(add(jobs.map(({hits}) => hits)))
})

test('the lamp follows the hour of the visitor', async () => {
  for (const [hour, usual] of [
    [0, 1],
    [12, 0]
  ] as const) {
    const later = await api.answer(new Request('https://veille.test/api/traffic'), NOW + hour * HOUR)
    const {level, requests_per_hour, peak} = v.parse(Traffic, await later.json())
    expect(level).toBe(requests_per_hour >= 0.3 * (peak ?? 0) ? 1 : 0)
    expect(requests_per_hour).toBeGreaterThan(usual ? 10_000 : 2000)
  }
})

const server = (file: string) =>
  readFileSync(new URL(`../../crates/veille-server/src/storage/${file}`, import.meta.url), 'utf8')

test('the periods and their steps are those of the server', () => {
  const units: Record<string, number> = {MINUTE, HOUR, DAY}
  const found = [...server('period.rs').matchAll(/Self::\w+ => (?:(\d+) \* )?(MINUTE|HOUR|DAY),/g)]
  const seconds = found.map(([, times = '1', unit = '']) => Number(times) * (units[unit] ?? 0))
  const windows = PERIODS.map(period => spanOf(period, 0))
  expect(seconds).toEqual([...windows.map(({from}) => -from), ...windows.map(({step}) => step)])
})

test('what is written here from the server is still true there', () => {
  // The share of the usual peak where the lamp lights up, then the occurrences on the page of an issue.
  expect(server('traffic.rs')).toContain('LEVELS: [u64; 3] = [3,')
  expect(server('queries/occurrences.sql')).toContain('LIMIT 20)')
  expect(server('log/mod.rs')).toContain('PAGE: usize = 100;')
})

test('a run is the same in its list, its chart and its trace', async () => {
  for (const app of APPS)
    for (const {kind, key, hits, failures, p95_us} of await read(Totals, `jobs?app=${app}&period=24h`)) {
      const about = `app=${app}&period=24h`
      const runs = await read(Runs, `runs/${kind}/${key}?${about}`)
      const failed = await read(Runs, `runs/${kind}/${key}?${about}&order=errors`)
      expect(failed.length, key).toBe(Math.min(100, failures))
      if (hits > 20) continue
      expect(p95_us, key).toBe(Math.max(...runs.map(({duration_us}) => duration_us)))
    }
})

test('the errors that stopped days ago are still found', async () => {
  const task = (await read(Totals, 'jobs?period=30d')).find(({label}) => label === 'artisan carts:prune')
  const failed = await read(Runs, `runs/task/${task?.key}?period=30d&order=errors`)
  expect(failed).toHaveLength(task?.failures ?? 0)
  expect(failed.length).toBeGreaterThan(20)
})

test('the longest runs are those of the whole period', async () => {
  const [longest] = await read(Runs, 'runs/job/11?period=30d&order=longest')
  const [recent] = await read(Runs, 'runs/job/11?period=1h&order=longest')
  expect(longest?.duration_us).toBeGreaterThan(recent?.duration_us ?? Infinity)
  const slow = await read(SlowRequests, 'slow-requests?period=30d')
  const days = new Set(slow.map(({occurred_at}) => occurred_at.slice(0, 10)))
  expect(days.size).toBeGreaterThan(20)
})

test('the latest trace of a query has this query', async () => {
  for (const app of APPS)
    for (const period of PERIODS)
      for (const {label, trace_id} of await read(Costs, `queries?app=${app}&period=${period}`)) {
        const events = await read(Trace, `traces/${trace_id}?app=${app}`)
        expect(
          events.map(event => event.label),
          trace_id ?? ''
        ).toContain(label)
      }
})

test.for(['0', '1', '999999999901', '7364920184650231994', '12.5', 'x'])('there is no trace %s', async id => {
  expect(await read(Trace, `traces/${id}`)).toEqual([])
})

const search = async (query: string) => await read(LogPage, `log?${query}`)

test('the log goes on from page to page, each line once, and leads to its trace', async () => {
  const first = await search('period=24h')
  expect(first).toMatchObject({any: true, lines: {length: 100}})
  const second = await search(`period=24h&before=${first.next}`)
  const lines = [...first.lines, ...second.lines]
  const times = lines.map(({start_us}) => start_us)
  expect(new Set(times).size).toBe(200)
  expect(times).toEqual(times.toSorted((a, b) => b - a))
  expect(times[0]).toBeLessThan(NOW * 1e6)
  for (const {trace_id, start_us, level, message} of lines.filter((_, index) => index % 20 === 0)) {
    const events = await read(Trace, `traces/${trace_id}`)
    expect(events).toContainEqual(expect.objectContaining({kind: 'log', start_us, status: level, label: message}))
  }
})

test('the number of an order finds all that was written about it', async () => {
  const {lines} = await search('q=CONFIRMATION+sent')
  const number = lines[0]?.message.match(/\d+/)?.[0] ?? ''
  const found = await search(`q=${number}`)
  expect(found.next).toBeNull()
  expect(found.lines.map(({message}) => message.replace(number, '…')).toSorted()).toEqual([
    'Order …: confirmation sent',
    'Order …: paid',
    'Order …: payment started',
    'Order …: reservation asked'
  ])
  expect((await search(`q=sent+${number}`)).lines).toHaveLength(1)
  for (const absent of [number.slice(0, 5), number.slice(1), `${number}+signed`, '('])
    expect(await search(`q=${absent}`)).toMatchObject({lines: [], next: null, any: true})
})

test('an order that could not be paid asks nothing else', async () => {
  const [line] = (await search('q=stays+open')).lines
  const number = line?.message.match(/\d+/)?.[0]
  expect((await search(`q=${number}`)).lines).toHaveLength(2)
  const events = await read(Trace, `traces/${line?.trace_id}`)
  expect(new Set(events.map(({entry_id}) => entry_id)).size).toBe(1)
})

test('the log is searched by level, and says when an application does not send it', async () => {
  const levels = async (query: string) => new Set((await search(`period=7d&${query}`)).lines.map(({level}) => level))
  expect(await levels('level=300')).toEqual(new Set([300, 400]))
  expect(await levels('level=400')).toEqual(new Set([400]))
  // No line of the demo is worse than an error, and no cursor reads what is still to come.
  expect(await levels('level=500')).toEqual(new Set())
  expect((await search('before=1e99')).lines).toEqual((await search('')).lines)
  expect(await search('app=2')).toEqual({lines: [], next: null, reached_us: null, any: false})
})
