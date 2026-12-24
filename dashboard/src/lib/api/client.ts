import * as v from 'valibot'
import {FIRST_APP, appOf} from '#lib/links.ts'
import {periodOf, type Period} from '#lib/period.ts'
import {Chart, type IssueState} from './schemas.ts'

/** In milliseconds. Without it, a connection cut without notice would leave the screen waiting forever. */
const TIMEOUT = 30_000

/** The API answered with an error status. */
export class ApiError extends Error {
  readonly status: number

  constructor(status: number) {
    super(`HTTP ${status}`)
    this.status = status
  }
}

/** What asks: a screen, whose address says which application it is about. */
interface Asker {
  fetch: typeof globalThis.fetch
  url: {searchParams: Pick<URLSearchParams, 'get'>}
}

async function request(
  {fetch, url}: Asker,
  path: string,
  query: Record<string, string> = {},
  init?: RequestInit
): Promise<Response> {
  const app = appOf(url)
  const search = new URLSearchParams(app === FIRST_APP ? query : {app, ...query})
  const address = search.size ? `${path}?${search}` : path
  const response = await fetch(`/api/${address}`, {signal: AbortSignal.timeout(TIMEOUT), ...init})
  if (!response.ok) throw new ApiError(response.status)
  return response
}

/** Reads one address of the API and checks the shape of its answer. */
export async function read<const Schema extends v.GenericSchema>(
  asker: Asker,
  schema: Schema,
  path: string,
  query: Record<string, string> = {}
): Promise<v.InferOutput<Schema>> {
  const response = await request(asker, path, query)
  return v.parse(schema, await response.json())
}

/** The chart above a list. Without it, the list is still worth showing: null says that it could not be read. */
export const readChart = (asker: Asker, name: string, query: Record<string, string>): Promise<Chart | null> =>
  read(asker, Chart, `charts/${name}`, query).catch(() => null)

interface Reading<Rows> {
  rows: Rows
  chart: Chart | null
  period: Period
  key: string
}

/** A list and the chart above it, which have the same name. With a key, the chart is only about that line. */
export async function readList<const Schema extends v.GenericSchema>(
  asker: Asker,
  schema: Schema,
  name: string,
  key: string = ''
): Promise<Reading<v.InferOutput<Schema>>> {
  const period = periodOf(asker.url)
  const [rows, chart] = await Promise.all([
    read(asker, schema, name, {period}),
    readChart(asker, name, key ? {period, key} : {period})
  ])
  return {rows, chart, period, key}
}

export async function setIssueState(url: Asker['url'], id: number, state: IssueState): Promise<void> {
  const init = {method: 'PATCH', headers: {'content-type': 'application/json'}, body: JSON.stringify({state})}
  await request({fetch, url}, `issues/${id}`, {}, init)
}
