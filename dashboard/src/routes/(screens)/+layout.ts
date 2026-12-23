import {read} from '#lib/api/client.ts'
import {Losses} from '#lib/api/schemas.ts'
import {periodOf} from '#lib/period.ts'
import type {LayoutLoad} from './$types'

/** The events lost in the period, read again with each screen: they make its figures incomplete. */
export const load: LayoutLoad = async ({fetch, url, route}) => ({
  screen: route.id,
  losses: await read(fetch, Losses, 'losses', {period: periodOf(url)}).catch(() => null)
})
