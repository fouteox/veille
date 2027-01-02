<script lang="ts">
  import {tick} from 'svelte'
  import {invalidate} from '$app/navigation'
  import {page} from '$app/state'
  import {advice} from '#lib/api/advice.ts'
  import {decide} from '#lib/api/client.ts'
  import type {Decision, ListedIssue} from '#lib/api/schemas.ts'
  import {decisions} from '#lib/decisions.svelte.ts'
  import {appOf} from '#lib/links.ts'
  import {m} from '#lib/paraglide/messages.js'

  // `alone`: no list around says the state of this issue.
  let {issue, readAt, alone = false}: {issue: ListedIssue; readAt: number; alone?: boolean} = $props()
  let current = $derived(decisions.stateOf(appOf(page.url), issue, readAt))
  let group = $state<HTMLElement>()
  // The list of the resolved issues does not say that this one waits.
  let isTold = $derived(current !== issue.state || current === 'next_deployment' || (alone && current !== 'todo'))
  let busy = $state(false)
  let failure = $state('')

  const texts: Record<Decision, () => string> = {
    todo: m.issue_reopen,
    resolved: m.issue_resolve,
    next_deployment: m.issue_resolve_next_deployment,
    ignored: m.issue_ignore
  }
  let actions = $derived.by((): Decision[] => {
    if (current !== 'todo') return ['todo']
    // Without a version, nothing would tell a deployment. A list has no room for a third button.
    return alone && issue.last_release ? ['resolved', 'next_deployment', 'ignored'] : ['resolved', 'ignored']
  })
  const done: Record<Decision, () => string> = {
    todo: m.issue_is_todo,
    resolved: m.issue_is_resolved,
    next_deployment: () => m.issue_awaits_deployment({release: issue.newest_release}),
    ignored: m.issue_is_ignored
  }

  async function choose(state: Decision) {
    // The answer may come when another issue, or another application, is on the screen.
    const {id} = issue
    const {url} = page
    busy = true
    failure = ''
    try {
      await decide(url, id, state)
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
  {#each actions as state (state)}
    <button class="plain" aria-disabled={busy} onclick={() => busy || choose(state)}>{texts[state]()}</button>
  {/each}
  <div role="status">
    {failure || (isTold ? done[current]() : '')}
  </div>
</div>

<style>
  button {
    display: inline-flex;
    font-size: 13px;
  }
  /* Its text, which has no edge, ends where the row does. */
  @media (min-width: 641px) {
    button:last-of-type {
      margin-right: -8px;
    }
  }
  /* A failure takes several lines, rather than pushing the buttons off the screen. */
  [role='status'] {
    max-width: 30ch;
    margin-left: auto;
    white-space: normal;
    overflow-wrap: anywhere;
  }
  div:empty {
    margin-top: 0;
  }
  @media (max-width: 640px) {
    .actions {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 8px;
    }
    [role='status'] {
      margin-left: 0;
    }
  }
</style>
