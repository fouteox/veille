import * as v from 'valibot'
import {FIRST_APP, appOf} from '#lib/links.ts'
import {periodOf, type Period} from '#lib/period.ts'
import {Chart, type Decision} from './schemas.ts'

/** In milliseconds. Without it, a connection cut without notice would leave the screen waiting forever. */
const TIMEOUT = 30_000
/** Veille goes through every day that it keeps, and writes some of them again. */
const ERASURE_TIMEOUT = 600_000

/**
 * Nobody sees these characters on the screen, and an assistant that reads what was copied there does. The four others
 * join letters or choose the look of an emoji: see `is_hidden` in assistants.rs.
 */
const HIDDEN = /(?!\u200c|\u200d|\ufe0e|\ufe0f)[\p{Default_Ignorable_Code_Point}\ufff9-\ufffb]/gu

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

/** Reads one address of the API and checks the shape of its answer, whose texts hide nothing. */
export async function read<const Schema extends v.GenericSchema>(
  asker: Asker,
  schema: Schema,
  path: string,
  query: Record<string, string> = {}
): Promise<v.InferOutput<Schema>> {
  const response = await request(asker, path, query)
  const text = await response.text()
  return v.parse(schema, JSON.parse(text.replace(HIDDEN, '')))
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

export async function decide(url: Asker['url'], id: number, state: Decision): Promise<void> {
  const init = {method: 'PATCH', headers: {'content-type': 'application/json'}, body: JSON.stringify({state})}
  await request({fetch, url}, `issues/${id}`, {}, init)
}

export async function erase(url: Asker['url'], id: number): Promise<void> {
  await request({fetch, url}, `issues/${id}`, {}, {method: 'DELETE', signal: AbortSignal.timeout(ERASURE_TIMEOUT)})
}
