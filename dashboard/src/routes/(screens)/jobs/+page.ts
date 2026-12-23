import {read, readList} from '#lib/api/client.ts'
import {RunTotals, Totals} from '#lib/api/schemas.ts'
import {periodOf} from '#lib/period.ts'
import type {PageLoad} from './$types'

export const load: PageLoad = async ({fetch, url}) => {
  const period = periodOf(url)
  const [jobs, queues] = await Promise.all([
    readList(fetch, RunTotals, 'jobs', period),
    read(fetch, Totals, 'queues', {period})
  ])
  return {...jobs, queues}
}
