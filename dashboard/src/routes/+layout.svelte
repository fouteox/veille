<script lang="ts">
  import '../app.css'
  import {onMount} from 'svelte'
  import {afterNavigate, beforeNavigate, invalidate, snapshot} from '$app/navigation'
  import {page, updated} from '$app/state'
  import ApplicationSwitch from '#lib/components/ApplicationSwitch.svelte'
  import LanguageSwitch from '#lib/components/LanguageSwitch.svelte'
  import Menu from '#lib/components/Menu.svelte'
  import {appOf} from '#lib/links.ts'
  import {m} from '#lib/paraglide/messages.js'
  import {trail} from '#lib/trail.svelte.ts'
  import type {LayoutProps} from './$types'

  let {data, children}: LayoutProps = $props()

  // The files of this page are those of the version that opened it: the next screen loads the new ones.
  beforeNavigate(({to, willUnload}) => {
    if (updated.current && to && !willUnload) location.href = to.url.href
  })
  afterNavigate(({to}) => {
    if (to) trail.visit(to.route.id, to.url)
  })
  // Read again, or found again with the button "back" of the browser, a trace still knows where it was opened from.
  snapshot({
    capture: () => ({app: trail.app, screen: trail.screen, issues: trail.issues, period: trail.period}),
    restore: left => {
      Object.assign(trail, left)
    }
  })

  /** The lamp and the number of issues, on every screen. A hidden tab asks nothing. */
  const look = () => {
    if (!document.hidden) void invalidate('app:traffic')
  }
  onMount(() => {
    // The server counts in full minutes.
    const timer = setInterval(look, 60_000)
    return () => clearInterval(timer)
  })
</script>

<svelte:document onvisibilitychange={look} />
<a class="skip" href="#content">{m.nav_skip()}</a>
<Menu traffic={data.traffic} applications={data.applications} />
<main id="content" tabindex="-1">
  <!-- The menu of a small screen has no room for the two choices. -->
  <div class="small"><ApplicationSwitch applications={data.applications} /></div>
  <!-- Nothing of what the reader left open or typed goes on with another application, issue or trace. -->
  {#key appOf(page.url) + page.url.pathname}{@render children()}{/key}
  <footer><LanguageSwitch /></footer>
</main>

<style>
  .skip {
    position: absolute;
    z-index: 3;
    top: 12px;
    left: 12px;
    padding: 5px 12px;
    background: var(--page);
    border: 1px solid var(--field);
    border-radius: 6px;
  }
  .skip:not(:focus) {
    clip-path: inset(50%);
  }
  main {
    max-width: 1440px;
    min-width: 0;
    padding: 0 28px 36px;
  }
  main:focus {
    outline: none;
  }
  .small,
  footer {
    display: none;
  }
  @media (max-width: 940px) {
    main {
      /* The last line climbs above the lamp. */
      padding: 0 16px 164px;
    }
    .small,
    footer {
      display: block;
    }
    footer {
      margin-top: 20px;
    }
  }
</style>
