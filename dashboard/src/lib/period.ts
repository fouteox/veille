import {fallback, parse, picklist, type InferOutput} from 'valibot'
import {m} from '#lib/paraglide/messages.js'

const Period = picklist(['1h', '24h', '7d', '30d'])
export type Period = InferOutput<typeof Period>

export const PERIODS = Period.options
export const DEFAULT_PERIOD: Period = '24h'
/** An issue opens on more than a day: it is often older. */
export const ISSUE_PERIOD: Period = '7d'

/** The period in the address of a screen. */
export const periodOf = (url: {searchParams: Pick<URLSearchParams, 'get'>}): Period =>
  parse(fallback(Period, DEFAULT_PERIOD), url.searchParams.get('period'))

export const periodName: Record<Period, () => string> = {
  '1h': m.period_1h,
  '24h': m.period_24h,
  '7d': m.period_7d,
  '30d': m.period_30d
}

/** The length of one step of a chart. */
export const stepName: Record<Period, () => string> = {
  '1h': m.step_1h,
  '24h': m.step_24h,
  '7d': m.step_7d,
  '30d': m.step_30d
}
