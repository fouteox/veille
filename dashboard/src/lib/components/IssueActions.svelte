<script lang="ts">
  import {tick} from 'svelte'
  import {invalidate} from '$app/navigation'
  import {page} from '$app/state'
  import {advice} from '#lib/api/advice.ts'
  import {setIssueState} from '#lib/api/client.ts'
  import type {Issue, IssueState} from '#lib/api/schemas.ts'
  import {decisions} from '#lib/decisions.svelte.ts'
  import {appOf} from '#lib/links.ts'
  import {m} from '#lib/paraglide/messages.js'

  // `alone`: no list around says the state of this issue.
  let {issue, readAt, alone = false}: {issue: Issue; readAt: number; alone?: boolean} = $props()
  let current = $derived(decisions.stateOf(appOf(page.url), issue, readAt))
  let group = $state<HTMLElement>()
  let busy = $state(false)
  let failure = $state('')

  const actions: Record<IssueState, {state: IssueState; text: () => string}[]> = {
    todo: [
      {state: 'resolved', text: m.issue_resolve},
      {state: 'ignored', text: m.issue_ignore}
    ],
    resolved: [{state: 'todo', text: m.issue_reopen}],
    ignored: [{state: 'todo', text: m.issue_reopen}]
  }
  const done: Record<IssueState, () => string> = {
    todo: m.issue_is_todo,
    resolved: m.issue_is_resolved,
    ignored: m.issue_is_ignored
  }

  async function choose(state: IssueState) {
    // The answer may come when another issue, or another application, is on the screen.
    const {id} = issue
    const {url} = page
    busy = true
    failure = ''
    try {
      await setIssueState(url, id, state)
      const focused = group?.contains(document.activeElement)
      decisions.record(appOf(url), id, state)
      await tick()
      // The chosen button is gone: keep the keyboard here, unless it left in the meantime.
      if (focused === true) group?.querySelector('button')?.focus()
      // The menu counts the issues to do.
      void invalidate('app:traffic')
    } catch (cause) {
      failure = advice(cause)
    } finally {
      busy = false
    }
  }
</script>

<div class="actions" bind:this={group}>
  {#each actions[current] as { state, text } (state)}
    <button class="plain" aria-disabled={busy} onclick={() => busy || choose(state)}>{text()}</button>
  {/each}
  <div role="status">
    {failure || (current !== issue.state || (alone && current !== 'todo') ? done[current]() : '')}
  </div>
</div>

<style>
  button {
    display: inline-flex;
    font-size: 13px;
  }
  button:last-of-type {
    margin-right: -8px;
  }
  /* A failure takes several lines, rather than pushing the buttons off the screen. */
  [role='status'] {
    max-width: 30ch;
    margin-left: auto;
    white-space: normal;
  }
  div:empty {
    margin-top: 0;
  }
  @media (max-width: 640px) {
    [role='status'] {
      margin-left: 0;
    }
    button {
      height: 44px;
      margin: 4px 8px 0 0;
      padding: 0 18px;
      border-color: var(--field);
    }
  }
</style>
