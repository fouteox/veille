import * as v from 'valibot'
import {read} from './api/client.ts'
import {LogPage} from './api/schemas.ts'
import {periodOf, type Period} from './period.ts'
import {levels} from '../../../protocol/v1.json' with {type: 'json'}

/** The server gives up a long search after a short time, and says where to go on. Beyond, the reader decides. */
const ROUNDS = 10

const Level = v.picklist(['', 'warning', 'error'])

export interface Search {
  period: Period
  q: string
  /** The lowest level shown. Empty: all of them. */
  level: v.InferOutput<typeof Level>
}

/** The search in the address of the screen. */
export const searchOf = (url: {searchParams: Pick<URLSearchParams, 'get'>}): Search => ({
  period: periodOf(url),
  q: url.searchParams.get('q')?.trim() ?? '',
  level: v.parse(v.fallback(Level, ''), url.searchParams.get('level'))
})

/** The next lines of a search. Goes on by itself until it finds one. */
export async function readLog(
  asker: Parameters<typeof read>[0],
  search: Search,
  before: string = '',
  rounds: number = ROUNDS
): Promise<LogPage> {
  const {period, q, level} = search
  const page = await read(asker, LogPage, 'log', {
    period,
    ...(q && {q}),
    ...(level && {level: String(levels[level])}),
    ...(before && {before})
  })
  if (page.lines.length || page.next === null || rounds === 1) return page
  return readLog(asker, search, page.next, rounds - 1)
}
