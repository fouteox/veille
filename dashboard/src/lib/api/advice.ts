import {m} from '#lib/paraglide/messages.js'
import {ApiError} from './client.ts'

/** What the reader can do about a failed read or change. */
export function advice(cause: unknown): string {
  // What fetch throws, a wait that was too long included.
  if (cause instanceof TypeError || cause instanceof DOMException) return m.error_unreachable()
  // The server was probably updated since the page was opened.
  if (!(cause instanceof ApiError)) return m.error_unexpected()
  if (cause.status === 400) return m.error_address()
  if (cause.status === 403) return m.error_refused()
  if (cause.status === 404) return m.error_gone()
  if (cause.status === 429) return m.error_busy()
  if (cause.status === 500) return m.error_storage()
  // The proxy in front of Veille answers in its place.
  return cause.status > 500 ? m.error_unreachable() : m.error_unexpected()
}
