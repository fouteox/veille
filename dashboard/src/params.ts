import {defineParams} from '@sveltejs/kit/params'
import {Id, RunKind} from '#lib/api/schemas.ts'

export const params = defineParams({id: Id, runs: RunKind})
