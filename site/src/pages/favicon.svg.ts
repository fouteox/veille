import type {APIRoute} from 'astro'
import lamp from '../../../dashboard/static/favicon.svg?raw'

export const GET: APIRoute = () => new Response(lamp)
