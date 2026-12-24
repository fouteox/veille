import {readList} from '#lib/api/client.ts'
import {SlowRequests} from '#lib/api/schemas.ts'
import type {PageLoad} from './$types'

export const load: PageLoad = event => readList(event, SlowRequests, 'slow-requests')
