import {read, readList} from '#lib/api/client.ts'
import {RunTotals, Totals} from '#lib/api/schemas.ts'
import {periodOf} from '#lib/period.ts'
import type {PageLoad} from './$types'

export const load: PageLoad = async event => {
  const [jobs, queues] = await Promise.all([
    readList(event, RunTotals, 'jobs'),
    read(event, Totals, 'queues', {period: periodOf(event.url)})
  ])
  return {...jobs, queues}
}
