import {read, readList} from '#lib/api/client.ts'
import {RunTotals, Totals} from '#lib/api/schemas.ts'
import {periodOf} from '#lib/period.ts'
import type {PageLoad} from './$types'

export const load: PageLoad = async event => {
  const period = periodOf(event.url)
  const [jobs, queues] = await Promise.all([
    readList(event, RunTotals, 'jobs', period),
    read(event, Totals, 'queues', {period})
  ])
  return {...jobs, queues}
}
