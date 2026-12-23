<script lang="ts">
  import {page} from '$app/state'
  import {change} from '#lib/links.ts'

  interface Tab {
    text: string
    /** What the tab changes in the address. */
    changes: Parameters<typeof change>[1]
    current: boolean
  }
  let {label, tabs}: {label: string; tabs: Tab[]} = $props()
</script>

<!-- The choice is in the address. The page keeps its place, and the keyboard its tab. -->
<div class="tabs" role="group" aria-label={label} data-sveltekit-reset="false">
  {#each tabs as { text, changes, current } (text)}
    <a href={change(page.url, changes)} aria-current={current ? 'true' : undefined}>{text}</a>
  {/each}
</div>

<style>
  .tabs {
    display: flex;
    padding: 2px;
    border-radius: 8px;
    background: var(--soft);
    font-size: 13px;
  }
  a {
    padding: 5px 12px;
    border-radius: 6px;
    color: var(--muted);
    white-space: nowrap;
  }
  a:hover {
    color: var(--text);
  }
  a:focus-visible {
    outline-offset: -4px;
  }
  [aria-current] {
    color: var(--page);
    background: var(--text);
    font-weight: 600;
  }
  [aria-current]:hover {
    color: var(--page);
  }
  @media (max-width: 640px) {
    .tabs {
      width: 100%;
    }
    a {
      display: grid;
      flex: auto;
      place-items: center;
      min-height: 40px;
      padding: 4px 6px;
      text-align: center;
      white-space: normal;
    }
  }
  /* Colors imposed by the system: backgrounds disappear, the chosen tab must stay visible. */
  @media (forced-colors: active) {
    [aria-current] {
      forced-color-adjust: none;
      color: HighlightText;
      background: Highlight;
    }
  }
</style>
