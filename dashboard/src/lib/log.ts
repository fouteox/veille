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
  {period, q, level}: Search,
  from: string = ''
): Promise<LogPage> {
  const query = {period, ...(q && {q}), ...(level && {level: String(levels[level])})}
  let before = from
  for (let round = 1; ; round++) {
    // oxlint-disable-next-line no-await-in-loop -- each round starts where the previous one stopped
    const page = await read(asker, LogPage, 'log', {...query, ...(before && {before})})
    if (page.lines.length || page.next === null || round === ROUNDS) return page
    before = page.next
  }
}
