import type {ClientInit, HandleClientError} from '@sveltejs/kit/hooks'
import {advice} from '#lib/api/advice.ts'
import {m} from '#lib/paraglide/messages.js'
import {getLocale, overwriteGetLocale, overwriteSetLocale, setLocale} from '#lib/paraglide/runtime.js'

export const init: ClientInit = () => {
  // Paraglide stores the first language it finds as if the reader had chosen it: that of the browser may change.
  const choose = setLocale
  overwriteSetLocale(() => undefined)
  const locale = getLocale()
  overwriteSetLocale(choose)
  // Paraglide reads the storage at each message: a choice made in another tab would mix two languages in this one.
  overwriteGetLocale(() => locale)
  document.documentElement.lang = locale
}

/** SvelteKit itself only complains about an address without a screen. */
export const handleError: HandleClientError = ({kind, error}) => ({
  message: kind === 'framework' ? m.error_address() : advice(error)
})
