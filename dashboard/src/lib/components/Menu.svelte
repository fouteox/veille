<script lang="ts">
  import {page} from '$app/state'
  import type {Application, Traffic} from '#lib/api/schemas.ts'
  import {number} from '#lib/format.ts'
  import {link} from '#lib/links.ts'
  import {m} from '#lib/paraglide/messages.js'
  import {sectionOf, sections} from '#lib/screens.ts'
  import {trail} from '#lib/trail.svelte.ts'
  import ApplicationSwitch from './ApplicationSwitch.svelte'
  import Lamp from './Lamp.svelte'
  import LanguageSwitch from './LanguageSwitch.svelte'

  let {traffic, applications}: {traffic: Traffic | null; applications: Application[]} = $props()
  // A trace belongs to the screen it was opened from.
  let current = $derived(sectionOf(page.params.id === undefined ? page.url.pathname : trail.screen))
</script>

<aside>
  <div class="brand">Veille<LanguageSwitch /></div>
  <div class="applications"><ApplicationSwitch {applications} /></div>
  <nav aria-label={m.nav_label()}>
    {#each sections as section (section.path)}
      {const {path, title, short, icon: Icon} = $derived(section)}
      <a href={link(page.url, path, {period: trail.period})} aria-current={section === current ? 'page' : undefined}>
        <Icon />
        <span class={{long: short}}>{title()}</span>
        {#if short}<span class="short" aria-hidden="true">{short()}</span>{/if}
        {#if path === '/issues' && traffic?.todo.length}<small>{number(traffic.todo.length)}</small>{/if}
      </a>
    {/each}
  </nav>
  <Lamp {traffic} />
</aside>

<style>
  /* The menu stays in sight along a long list. */
  aside {
    position: sticky;
    top: 0;
    display: flex;
    flex-direction: column;
    height: 100vh;
    overflow: auto;
    padding: 18px 12px;
    color: var(--muted);
    background: var(--menu);
    border-right: 1px solid var(--line);
  }
  .brand {
    display: flex;
    justify-content: space-between;
    margin: 0 4px 20px 8px;
    color: var(--text);
    font-size: 17px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }
  a {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 34px;
    margin-bottom: 2px;
    padding: 0 8px;
    border-radius: 6px;
    white-space: nowrap;
  }
  a:hover {
    color: var(--text);
    background: var(--soft);
  }
  a[aria-current] {
    color: var(--text);
    background: var(--selected);
    font-weight: 600;
  }
  small {
    margin-left: auto;
    font-size: 12px;
    font-weight: 600;
  }
  .short {
    display: none;
  }
  /* On a small screen, the menu becomes a bar at the bottom, under the thumb. */
  @media (max-width: 940px) {
    .brand,
    .applications {
      display: none;
    }
    aside {
      position: fixed;
      /* Above the column titles, which stay in sight as well. */
      z-index: 2;
      inset: auto 0 0;
      height: auto;
      padding: 4px;
      background: var(--page);
      border: 0;
      border-top: 1px solid var(--line);
    }
    nav {
      display: grid;
      grid-auto-columns: 1fr;
      grid-auto-flow: column;
    }
    a {
      flex-direction: column;
      justify-content: center;
      gap: 3px;
      height: 52px;
      margin: 0;
      padding: 0;
      font-size: 11px;
    }
    a[aria-current] {
      background: none;
    }
    a :global(svg) {
      width: 20px;
      height: 20px;
    }
    /* It starts at the right of the icon, however long it is. */
    small {
      position: absolute;
      translate: calc(50% + 6px) -14px;
      min-width: 18px;
      padding: 1px 5px;
      color: var(--page);
      background: var(--text);
      border-radius: 9px;
      font-size: 11px;
      text-align: center;
    }
  }
  /* The short title is seen, the whole title is read aloud. */
  @media (max-width: 640px) {
    .short {
      display: inline;
    }
    .long {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
    }
  }
  /* Colors imposed by the system: backgrounds disappear, the current screen must stay visible. */
  @media (forced-colors: active) {
    a[aria-current] {
      forced-color-adjust: none;
      color: HighlightText;
      background: Highlight;
    }
  }
</style>
