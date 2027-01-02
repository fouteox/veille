// Written by the agent, to keep in sight even when the stack is folded.
const NOTE = /^(caused by:|\[\d+ frames? omitted\])/
// Lines that do not come from the code of the application. The server groups exceptions with the same rule:
// protocol/stacks.json compares both.
const FOREIGN = /^(vendor\/|\[internal\]|\[external\]|public\/index\.php:|artisan:|bin\/console:|src\/main\.rs:)/

// A file of the application and its line, which a Blade template does not have, then the function. Those of the system
// start with `./`, and the templates of a Symfony bundle with `@`. What the framework writes is in no repository. Unlike
// above, `src/main.rs` counts: it groups nothing, but its code can be read.
const PLACE = /^((?!vendor\/|storage\/framework\/|var\/cache\/|\.\/|@|caused by:)[^[].*?\.\w+)(?::(\d+))?(?: |$)/

export const isOwn = (line: string): boolean => !FOREIGN.test(line)

/** The first call made by the application, or else the closest to it. */
export function firstCall(stack: string): string {
  const calls = stack.split('\n').filter(line => !NOTE.test(line))
  return calls.find(isOwn) ?? calls.find(line => line.startsWith('[external]')) ?? calls[0] ?? ''
}

/** Where a line of a stack is in the code of the application. Null when that code does not hold it. */
export function placeOf(line: string): {path: string; line: string} | null {
  const [, path = '', number = ''] = PLACE.exec(line) ?? []
  return path === '' ? null : {path, line: number}
}

/** A folded stack: the notes of the agent and the first call made by the application. */
export function digest(stack: string): string[] {
  const lines = stack.split('\n')
  const first = firstCall(stack)
  const at = lines.findIndex(line => line === first)
  return lines.filter((line, index) => index === at || NOTE.test(line))
}
