<script lang="ts">
  import {m} from '#lib/paraglide/messages.js'
  import {getLocale} from '#lib/paraglide/runtime.js'

  let guide = $derived(`${getLocale() === 'fr' ? '/fr' : ''}/docs/installation/`)
</script>

<!-- At the end of the page, where the link that skips the menu stays the first one, but shown at its top. -->
<aside aria-label={m.demo_label()}>
  <span>{m.demo_notice()}</span>
  <a href={guide}>{m.demo_install()}</a>
</aside>

<style>
  :global(body) {
    display: flex;
    flex-direction: column;
  }
  aside {
    order: -1;
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 2px 14px;
    padding: 8px 16px;
    font-size: 13px;
    color: var(--page);
    background: var(--text);
  }
  /* Next to the menu, it stays in sight and takes a known height, which the menu leaves to it. */
  @media (min-width: 941px) {
    aside {
      position: sticky;
      top: 0;
      z-index: 3;
      align-items: center;
      height: 36px;
      padding-block: 0;
    }
    :global(body .app) {
      min-height: calc(100vh - 36px);
    }
    :global(body .app > aside) {
      top: 36px;
      height: calc(100vh - 36px);
    }
  }
  a {
    font-weight: 600;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
</style>
