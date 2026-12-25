import {readLog, searchOf} from '#lib/log.ts'
import type {PageLoad} from './$types'

export const load: PageLoad = async event => {
  const search = searchOf(event.url)
  return {search, log: await readLog(event, search)}
}
