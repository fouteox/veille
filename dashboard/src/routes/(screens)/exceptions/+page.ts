import {readList} from '#lib/api/client.ts'
import {Exceptions} from '#lib/api/schemas.ts'
import {periodOf} from '#lib/period.ts'
import type {PageLoad} from './$types'

export const load: PageLoad = event => readList(event, Exceptions, 'exceptions', periodOf(event.url))
