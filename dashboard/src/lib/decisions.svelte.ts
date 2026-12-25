import {SvelteMap} from 'svelte/reactivity'
import type {Decision, ListedIssue} from './api/schemas.ts'

/**
 * The states chosen on this page, by issue. An issue stays in place once it is resolved: the reader sees what changed
 * and can go back on it. A decision made during a refresh is not in its answer yet, so it wins over older readings.
 */
class Decisions {
  readonly #made = new SvelteMap<string, {state: Decision; at: number}>()

  /** The issues of each application have their own numbers. */
  static #key = (app: string, id: number) => `${app}/${id}`

  record(app: string, id: number, state: Decision): void {
    this.#made.set(Decisions.#key(app, id), {state, at: performance.now()})
  }

  /** The state of an issue read at this moment, or the one chosen since. */
  stateOf(app: string, {id, state}: ListedIssue, readAt: number): Decision {
    const decision = this.#made.get(Decisions.#key(app, id))
    return decision && decision.at > readAt ? decision.state : state
  }
}

export const decisions = new Decisions()
