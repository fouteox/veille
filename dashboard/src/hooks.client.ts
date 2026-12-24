import type {ClientInit, HandleClientError} from '@sveltejs/kit/hooks'
import {advice} from '#lib/api/advice.ts'
import {ApiError} from '#lib/api/client.ts'
import {m} from '#lib/paraglide/messages.js'
import {getLocaleForUrl, overwriteGetLocale} from '#lib/paraglide/runtime.js'

export const init: ClientInit = () => {
  // Unlike getLocale, this does not store the language of the browser as if the reader had chosen it: it may change.
  const locale = getLocaleForUrl(location.href)
  // Paraglide reads the storage at each message: a choice made in another tab would mix two languages in this one.
  overwriteGetLocale(() => locale)
  document.documentElement.lang = locale
}

/** SvelteKit itself only complains about an address without a screen. */
export const handleError: HandleClientError = ({kind, error}) => {
  // Without this, a fault of the page itself would leave no trace: SvelteKit only logs without this hook.
  if (kind === 'unknown' && !(error instanceof ApiError)) console.error(error)
  return {message: kind === 'framework' ? m.error_address() : advice(error)}
}
