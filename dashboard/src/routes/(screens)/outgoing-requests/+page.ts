import {readList} from '#lib/api/client.ts'
import {Costs} from '#lib/api/schemas.ts'
import {keyOf} from '#lib/links.ts'
import {periodOf} from '#lib/period.ts'
import type {PageLoad} from './$types'

export const load: PageLoad = event =>
  readList(event, Costs, 'outgoing-requests', periodOf(event.url), keyOf(event.url))
