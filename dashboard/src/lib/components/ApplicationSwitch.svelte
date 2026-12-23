<script lang="ts">
  import {goto} from '$app/navigation'
  import {page} from '$app/state'
  import type {Application} from '#lib/api/schemas.ts'
  import {number} from '#lib/format.ts'
  import {appOf, link} from '#lib/links.ts'
  import {m} from '#lib/paraglide/messages.js'
  import {sectionOf} from '#lib/screens.ts'
  import {trail} from '#lib/trail.svelte.ts'

  let {applications}: {applications: Application[]} = $props()
  let choice = $state<HTMLElement>()
  let current = $derived(appOf(page.url))
  let sorted = $derived(applications.toSorted((a, b) => a.name.localeCompare(b.name)))

  function text({name, todo}: Application): string {
    const shown = name || m.application_unnamed()
    return todo ? m.application_todo({name: shown, count: number(todo)}) : shown
  }
  /** The same screen of the other application. It has neither this issue nor this trace: the list, then. */
  async function open(app: string) {
    const {pathname} = page.url
    const path = Object.keys(page.params).length ? sectionOf(trail.screen)?.path : pathname
    await goto(link(page.url, path ?? '/issues', {app, period: trail.period}))
    // A new screen starts from its top. The keyboard stays on the choice, which it may be going through.
    choice?.focus()
  }
</script>

<!-- Alone, an application needs no choice. -->
{#if applications.some(({id}) => String(id) !== current)}
  <select
    aria-label={m.application()}
    value={current}
    bind:this={choice}
    onchange={({currentTarget: {value}}) => void open(value)}
  >
    {#each sorted as application (application.id)}
      <option value={String(application.id)}>{text(application)}</option>
    {/each}
  </select>
{/if}

<style>
  select {
    width: 100%;
    height: 34px;
    margin-bottom: 14px;
    padding: 0 6px;
    font: inherit;
    font-weight: 600;
    text-overflow: ellipsis;
    color: var(--text);
    background: var(--page);
    border: 1px solid var(--field);
    border-radius: 6px;
    cursor: pointer;
  }
  /* Above the title of the screen, and as large as a finger. */
  @media (max-width: 940px) {
    select {
      height: 44px;
      margin: 14px 0 0;
      font-size: 16px;
    }
  }
  option {
    font-weight: 400;
    color: var(--text);
    background: var(--page);
  }
</style>
