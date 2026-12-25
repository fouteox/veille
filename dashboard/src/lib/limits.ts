// These limits belong to the server: limits.test.ts compares them.

/** Lines the server sends at most. */
export const LIST_LIMIT = 100
/** The same, for the lists of routes and jobs, whose totals are therefore true. */
export const TOTALS_LIMIT = 5000
/** Events shown at most in a trace. The server sends one more when the trace goes on. */
export const TRACE_LIMIT = 2000
/** Beyond, the server no longer counts the users of an issue one by one. */
export const USERS_LIMIT = 100
/** The lowest peak of traffic the server uses, even when the site receives less. In requests per hour. */
export const LEAST_PEAK = 50

/** Lines drawn at once. The rest comes while scrolling. */
export const PAGE_SIZE = 100
