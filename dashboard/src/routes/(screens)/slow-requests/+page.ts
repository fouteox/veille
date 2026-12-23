import {readList} from '#lib/api/client.ts'
import {SlowRequests} from '#lib/api/schemas.ts'
import {periodOf} from '#lib/period.ts'
import type {PageLoad} from './$types'

export const load: PageLoad = ({fetch, url}) => readList(fetch, SlowRequests, 'slow-requests', periodOf(url))
