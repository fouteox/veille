import {expect, test} from 'vite-plus/test'
import type {LogPage} from './api/schemas.ts'
import {readLog, searchOf} from './log.ts'

const url = (address: string) => new URL(address, 'http://veille.test')

const line = {start_us: 1, level: 200, message: 'Order 290255 paid', cut: false, trace_id: '9'}
const answer = (next: string | null, lines: LogPage['lines'] = []): LogPage => ({lines, next, reached_us: 1, any: true})

/** Gives these answers, the last one again and again, and remembers what it was asked. */
function server(...answers: LogPage[]) {
  const asked: string[] = []
  const fetch = (address: string | URL | Request) => {
    asked.push(address instanceof Request ? address.url : address.toString())
    return Promise.resolve(Response.json(answers[Math.min(asked.length, answers.length) - 1]))
  }
  return {asked, asker: {fetch, url: url('/log')}}
}

test('a search is read from the address, whatever it holds', () => {
  expect(searchOf(url('/log'))).toEqual({period: '24h', q: '', level: ''})
  expect(searchOf(url('/log?q=+order%20290255+&level=warning&period=7d'))).toEqual({
    period: '7d',
    q: 'order 290255',
    level: 'warning'
  })
  expect(searchOf(url('/log?level=constructor'))).toMatchObject({level: ''})
})

test('a long search goes on by itself until it finds a line', async () => {
  const {asked, asker} = server(answer('20000-9'), answer('20000-5'), answer('20000-1', [line]))
  const page = await readLog(asker, {period: '24h', q: 'a&b', level: 'error'})
  expect(page.lines).toEqual([line])
  const query = '/api/log?period=24h&q=a%26b&level=400'
  expect(asked).toEqual([query, `${query}&before=20000-9`, `${query}&before=20000-5`])
})

test('it stops at the end of the period, or lets the reader decide', async () => {
  const search = {period: '24h', q: '', level: ''} as const
  const ended = server(answer(null))
  await readLog(ended.asker, search, '20000-9')
  expect(ended.asked).toEqual(['/api/log?period=24h&before=20000-9'])
  const endless = server(answer('20000-9'))
  expect((await readLog(endless.asker, search)).next).toBe('20000-9')
  expect(endless.asked).toHaveLength(10)
})
