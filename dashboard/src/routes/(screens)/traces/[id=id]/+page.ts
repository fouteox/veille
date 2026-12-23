import {read} from '#lib/api/client.ts'
import {Trace} from '#lib/api/schemas.ts'
import type {PageLoad} from './$types'

export const load: PageLoad = async ({fetch, params: {id}}) => ({events: await read(fetch, Trace, `traces/${id}`)})
