import {expect, test} from 'vite-plus/test'
import {line, reason, summary, title, typeName} from './issues.ts'
import {issue} from './testing.ts'

test('an issue says what is wrong, from its last occurrence', () => {
  expect(reason(issue())).toBe('')
  const failure = issue({type: 'failure', status: 502})
  expect(reason(failure)).toBe('Status 502')
  expect(reason({...failure, cause_host: 'api.test', cause_status: 503})).toBe('Status 502, api.test answered 503')
  // A job has no status.
  expect(reason({...failure, entry_kind: 'job', cause_host: 'api.test', cause_status: 599})).toBe(
    'api.test did not answer'
  )
  expect(reason(issue({type: 'slow_request', duration_us: 1_540_000, limit: 1_000_000}))).toBe(
    '1.54s last time, threshold 1s'
  )
  const repeated = issue({type: 'n_plus_one', repeats: 12})
  expect(reason({...repeated, query_location: 'app/Blog.php:14'})).toBe('12 times in the last request, app/Blog.php:14')
  expect(reason({...repeated, entry_kind: 'job', repeats: 1200})).toBe('1,200 times in the last run')
})

test('the list says where an issue happened, unless its name already does', () => {
  expect(line(issue({exception_class: 'App\\Refusal', message: 'Refused'}))).toBe('GET /a · Refused')
  expect(line(issue({exception_class: 'App\\Refusal'}))).toBe('GET /a')
  const vague = issue({exception_class: '*errors.errorString', message: 'refused'})
  expect([title(vague), line(vague)]).toEqual(['refused', 'GET /a · *errors.errorString'])
  expect(line(issue({type: 'n_plus_one', repeats: 12}))).toBe('GET /a · 12 times in the last request')
  expect(line(issue({type: 'failure', status: 502}))).toBe('Status 502')
})

test('a missed task gives its dates', () => {
  const task = issue({type: 'missed_task', entry_kind: 'task', scheduled_at: '2026-12-21T23:12:00Z'})
  expect(summary(task)).toBe('Due on Dec 22, 00:12:00, the scheduler was stopped')
  expect(summary({...task, next_run_at: '2026-12-22T23:12:00Z'})).toMatch(/stopped, next run on Dec 23, 00:12:00$/)
})

test('a logged error is not taken for an exception', () => {
  expect(typeName({type: 'exception', exception_class: 'App\\Refusal'})).toBe('Error')
  expect(typeName({type: 'exception', exception_class: 'Log::critical'})).toBe('Logged error')
  // The failure matters more than what logged it.
  expect(typeName({type: 'failure', exception_class: 'Log::error'})).toBe('Failure')
})

test('an issue has the name of its exception, else of the entry at fault', () => {
  expect(title(issue({exception_class: 'App\\Refusal'}))).toBe('App\\Refusal')
  expect(title(issue({type: 'failure', label: 'GET /'}))).toBe('GET /')
  expect(title(issue({type: 'n_plus_one', label: 'GET /'}))).toBe('N+1 in GET /')
})
