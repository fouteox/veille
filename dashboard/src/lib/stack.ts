// Written by the agent, to keep in sight even when the stack is folded.
const NOTE = /^(caused by:|\[\d+ frames? omitted\])/
// Lines that do not come from the code of the application. The server groups exceptions with the same rule:
// protocol/stacks.json compares both.
const FOREIGN = /^(vendor\/|\[internal\]|\[external\]|public\/index\.php:|artisan:|src\/main\.rs:)/

export const isOwn = (line: string): boolean => !FOREIGN.test(line)

/** A folded stack: the notes of the agent and the first call made by the application. */
export function digest(stack: string): string[] {
  const lines = stack.split('\n')
  const calls = lines.filter(line => !NOTE.test(line))
  const first = calls.find(isOwn) ?? calls.find(line => line.startsWith('[external]')) ?? calls[0]
  const at = lines.findIndex(line => line === first)
  return lines.filter((line, index) => index === at || NOTE.test(line))
}
