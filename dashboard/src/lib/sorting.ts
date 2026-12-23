import type {Cost, Total} from './api/schemas.ts'

/** The orders a complete list can take. Empty: the order of the server. */
export type Order = '' | 'errors' | 'client_errors' | 'longest'

const clientErrors = (row: Total | Cost) => ('client_errors' in row ? row.client_errors : 0)

/** The orders of errors leave out the lines that have none. An unknown duration comes last. */
export function arrange<Row extends Total | Cost>(rows: Row[], order: Order): Row[] {
  if (order === 'errors') return rows.filter(row => row.failures).toSorted((a, b) => b.failures - a.failures)
  if (order === 'client_errors') return rows.filter(clientErrors).toSorted((a, b) => clientErrors(b) - clientErrors(a))
  if (order === 'longest') return rows.toSorted((a, b) => (b.p95_us ?? 0) - (a.p95_us ?? 0))
  return rows
}
