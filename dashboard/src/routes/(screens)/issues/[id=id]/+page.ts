import {read, readChart} from '#lib/api/client.ts'
import {IssueDetails} from '#lib/api/schemas.ts'
import {periodOf} from '#lib/period.ts'
import type {PageLoad} from './$types'

export const load: PageLoad = async ({fetch, url, params: {id}}) => {
  const period = periodOf(url)
  const readAt = performance.now()
  const [details, chart] = await Promise.all([
    read(fetch, IssueDetails, `issues/${id}`, {period}),
    readChart(fetch, 'issues', {period, key: id})
  ])
  return {...details, chart, period, readAt}
}
