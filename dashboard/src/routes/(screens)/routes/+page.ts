import {readList} from '#lib/api/client.ts'
import {Totals} from '#lib/api/schemas.ts'
import {keyOf} from '#lib/links.ts'
import type {PageLoad} from './$types'

export const load: PageLoad = event => readList(event, Totals, 'routes', keyOf(event.url))
