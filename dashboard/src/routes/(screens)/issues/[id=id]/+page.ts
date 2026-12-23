import {read, readChart} from '#lib/api/client.ts'
import {IssueDetails} from '#lib/api/schemas.ts'
import {periodOf} from '#lib/period.ts'
import type {PageLoad} from './$types'

export const load: PageLoad = async event => {
  const {id} = event.params
  const period = periodOf(event.url)
  const readAt = performance.now()
  const [details, chart] = await Promise.all([
    read(event, IssueDetails, `issues/${id}`, {period}),
    readChart(event, 'issues', {period, key: id})
  ])
  return {...details, chart, period, readAt}
}
