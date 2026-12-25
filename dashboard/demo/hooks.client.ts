import type {ClientInit} from '@sveltejs/kit/hooks'
import {mount} from 'svelte'
import {ROOT} from '#lib/links.ts'
import {init as start} from '../src/hooks.client.ts'
import {Api} from './api.ts'
import Banner from './Banner.svelte'

// Around the dashboard as it is delivered: what it would ask to the server of Veille is answered in the page.

export {handleError} from '../src/hooks.client.ts'

const seconds = () => Date.now() / 1000
const api = new Api(seconds())
/** Between two messages of the live screen, in milliseconds. */
const PULSE = 250

/** What the live screen follows, in place of a connection. */
class LocalEventSource extends EventTarget {
  static readonly CLOSED = 2
  readonly readyState = 1
  readonly #timer = setInterval(() => {
    this.dispatchEvent(new MessageEvent('message', {data: JSON.stringify(api.counts(seconds()))}))
  }, PULSE)

  close(): void {
    clearInterval(this.#timer)
  }
}

export const init: ClientInit = async () => {
  // A server may also give this page for "/DEMO/" or "//demo/", where SvelteKit would load it again and again.
  if (!location.pathname.startsWith(ROOT)) {
    location.replace(ROOT)
    await new Promise(() => {})
  }
  await start()
  const network = globalThis.fetch
  globalThis.fetch = async (input, options) => {
    const request = new Request(input, options)
    return new URL(request.url).pathname.startsWith('/api/') ? api.answer(request, seconds()) : network(request)
  }
  Object.assign(globalThis, {EventSource: LocalEventSource})
  mount(Banner, {target: document.body})
}
