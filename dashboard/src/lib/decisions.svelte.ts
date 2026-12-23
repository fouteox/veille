import {SvelteMap} from 'svelte/reactivity'
import type {Issue, IssueState} from './api/schemas.ts'

/**
 * The states chosen on this page, by issue. An issue stays in place once it is resolved: the reader sees what changed
 * and can go back on it. A decision made during a refresh is not in its answer yet, so it wins over older readings.
 */
class Decisions {
  readonly #made = new SvelteMap<number, {state: IssueState; at: number}>()

  record(id: number, state: IssueState): void {
    this.#made.set(id, {state, at: performance.now()})
  }

  /** The state of an issue read at this moment, or the one chosen since. */
  stateOf({id, state}: Issue, readAt: number): IssueState {
    const decision = this.#made.get(id)
    return decision && decision.at > readAt ? decision.state : state
  }
}

export const decisions = new Decisions()
