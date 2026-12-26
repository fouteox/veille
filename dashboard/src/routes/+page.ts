import {redirect} from '@sveltejs/kit'
import {ROOT} from '#lib/links.ts'
import type {PageLoad} from './$types'

/** The program answers this by itself, without a script: this is for the development server. */
export const load: PageLoad = () => redirect(307, `${ROOT}issues`)
