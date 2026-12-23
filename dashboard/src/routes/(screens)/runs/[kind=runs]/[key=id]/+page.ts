import {fallback, parse, picklist} from 'valibot'
import {read, readChart} from '#lib/api/client.ts'
import {Runs} from '#lib/api/schemas.ts'
import {periodOf} from '#lib/period.ts'
import type {PageLoad} from './$types'

const Order = fallback(picklist(['latest', 'errors', 'longest']), 'latest')

export const load: PageLoad = async ({fetch, url, params: {kind, key}}) => {
  const period = periodOf(url)
  const order = parse(Order, url.searchParams.get('order'))
  const [runs, chart] = await Promise.all([
    read(fetch, Runs, `runs/${kind}/${key}`, {period, order}),
    readChart(fetch, `runs-${kind}`, {period, key})
  ])
  return {runs, chart, period}
}
