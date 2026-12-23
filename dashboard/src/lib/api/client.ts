import * as v from 'valibot'
import type {Period} from '#lib/period.ts'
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

async function request(fetch: typeof globalThis.fetch, path: string, init?: RequestInit): Promise<Response> {
  const response = await fetch(`/api/${path}`, {signal: AbortSignal.timeout(TIMEOUT), ...init})
  if (!response.ok) throw new ApiError(response.status)
  return response
}

/** Reads one address of the API and checks the shape of its answer. */
export async function read<const Schema extends v.GenericSchema>(
  fetch: typeof globalThis.fetch,
  schema: Schema,
  path: string,
  query: Record<string, string> = {}
): Promise<v.InferOutput<Schema>> {
  const search = new URLSearchParams(query)
  const response = await request(fetch, search.size ? `${path}?${search}` : path)
  return v.parse(schema, await response.json())
}

/** The chart above a list. Without it, the list is still worth showing: null says that it could not be read. */
export const readChart = (
  fetch: typeof globalThis.fetch,
  name: string,
  query: Record<string, string>
): Promise<Chart | null> => read(fetch, Chart, `charts/${name}`, query).catch(() => null)

interface Reading<Rows> {
  rows: Rows
  chart: Chart | null
  period: Period
  key: string
}

/** A list and the chart above it, which have the same name. With a key, the chart is only about that line. */
export async function readList<const Schema extends v.GenericSchema>(
  fetch: typeof globalThis.fetch,
  schema: Schema,
  name: string,
  period: Period,
  key: string = ''
): Promise<Reading<v.InferOutput<Schema>>> {
  const [rows, chart] = await Promise.all([
    read(fetch, schema, name, {period}),
    readChart(fetch, name, key ? {period, key} : {period})
  ])
  return {rows, chart, period, key}
}

export async function setIssueState(id: number, state: IssueState): Promise<void> {
  await request(fetch, `issues/${id}`, {
    method: 'PATCH',
    headers: {'content-type': 'application/json'},
    body: JSON.stringify({state})
  })
}
