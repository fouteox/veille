<script lang="ts">
  import RefreshCw from '@lucide/svelte/icons/refresh-cw'
  import type {Snippet} from 'svelte'
  import {refreshAll} from '$app/navigation'
  import {navigating, page} from '$app/state'
  import {appOf, link} from '#lib/links.ts'
  import {m} from '#lib/paraglide/messages.js'
  import {PERIODS, periodName, periodOf} from '#lib/period.ts'
  import {sectionOf} from '#lib/screens.ts'
  import Losses from './Losses.svelte'
  import Tabs from './Tabs.svelte'

  interface Props {
    title: string
    /** Where the link "Back" leads, on a screen opened from another. */
    back?: string | undefined
    /** What the title is followed by, in place of the choice of a period. */
    about?: string
    /** Offers the choice of a period. */
    periods?: boolean
    /** Shows even the losses already dismissed. */
    allLosses?: boolean
    children: Snippet
  }
  let {title, back, about, periods = false, allLosses = false, children}: Props = $props()

  let heading = $state<HTMLElement>()
  let period = $derived(periodOf(page.url))
  let views = $derived(back === undefined ? (sectionOf(page.url.pathname)?.views ?? []) : [])
  // Only said when there are several.
  let application = $derived.by(() => {
    const {applications = []} = page.data
    return applications.length > 1 ? applications.find(({id}) => String(id) === appOf(page.url))?.name : ''
  })
  let refreshing = $state(false)
  // What is shown stays true, and in place, until the answer.
  let busy = $derived(refreshing || navigating.to !== null)

  /** Opened from the list, a screen goes back in the history: a new visit would lose the filter and the place reached. */
  function leave(event: MouseEvent & {currentTarget: HTMLAnchorElement}) {
    if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return
    const {href} = event.currentTarget
    // Already on the way: the history has moved, and going back again would leave the list.
    const leaving = navigating.to?.url.href === href
    const before = window.navigation?.entries()[(navigation.currentEntry?.index ?? 0) - 1]
    if (!leaving && before?.url !== href) return
    event.preventDefault()
    if (!leaving) navigation.back()
  }

  async function refresh() {
    refreshing = true
    await refreshAll()
    refreshing = false
    // A failure replaces the whole screen, its button included: the keyboard starts again from the title.
    if (document.activeElement === document.body) document.querySelector('h1')?.focus()
  }
</script>

<svelte:head>
  <title>{[page.data['chart']?.label?.slice(0, 80), title, application, 'Veille'].filter(Boolean).join(' · ')}</title>
</svelte:head>

<header>
  {#if back !== undefined}<a class="back" href={back} onclick={leave}>{m.nav_back()}</a>{/if}
  <h1 tabindex="-1" bind:this={heading}>{title}</h1>
  {#if views.length}
    <nav aria-label={m.nav_views()}>
      {#each views as view (view.path)}
        <a
          href={link(page.url, view.path, {period})}
          aria-current={page.route.id?.endsWith(view.path) ? 'page' : undefined}
        >
          {view.title()}
        </a>
      {/each}
    </nav>
  {/if}
  {#if periods}
    <div class="end">
      <Tabs
        label={m.period()}
        tabs={PERIODS.map(name => ({text: periodName[name](), changes: {period: name}, current: name === period}))}
      />
    </div>
  {:else if about}
    <span class="end">{about}</span>
  {/if}
  <button class="plain" title={m.refresh()} aria-disabled={busy} onclick={() => busy || refresh()}>
    <RefreshCw /><span class="hidden">{m.refresh()}</span>
  </button>
</header>
{#if page.data.losses !== undefined}
  <!-- The button that dismisses the losses goes away with them: the keyboard starts again from the title. -->
  <Losses losses={page.data.losses} {period} always={allLosses} ondismiss={() => heading?.focus()} />
{/if}
<div class={{busy}} aria-busy={busy}>{@render children()}</div>

<style>
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 28px;
    min-height: 64px;
    padding-block: 14px;
  }
  h1 {
    font-size: 20px;
    font-weight: 600;
    line-height: 1.2;
    letter-spacing: -0.02em;
    overflow-wrap: anywhere;
  }
  h1:focus {
    outline: none;
  }
  .back {
    font-weight: 600;
  }
  nav {
    display: flex;
    gap: 20px;
  }
  nav a {
    padding: 8px 0 5px;
    color: var(--muted);
    border-bottom: 2px solid transparent;
  }
  nav a:hover,
  nav [aria-current] {
    color: var(--text);
  }
  nav [aria-current] {
    font-weight: 600;
    border-color: var(--text);
  }
  .end,
  button {
    margin-left: auto;
  }
  span.end {
    color: var(--muted);
  }
  .end + button {
    margin-left: -16px;
  }
  /* Still readable: what is shown stays true until the answer. */
  .busy {
    opacity: 0.8;
    transition: opacity 0.2s 0.15s;
  }
  /* The title and its button, then the views, then the period. */
  @media (max-width: 640px) {
    header {
      row-gap: 12px;
    }
    nav,
    .back ~ h1,
    .end {
      order: 1;
      width: 100%;
    }
    .end + button {
      margin-left: auto;
    }
  }
  @media (forced-colors: active) {
    nav a:not([aria-current]) {
      border-color: Canvas;
    }
  }
</style>
