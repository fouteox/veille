import {readList} from '#lib/api/client.ts'
import {RepeatedQueries} from '#lib/api/schemas.ts'
import {periodOf} from '#lib/period.ts'
import type {PageLoad} from './$types'

export const load: PageLoad = ({fetch, url}) => readList(fetch, RepeatedQueries, 'n-plus-one', periodOf(url))
