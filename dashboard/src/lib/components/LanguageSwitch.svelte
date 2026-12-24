<script lang="ts">
  import {getLocale, locales, setLocale} from '#lib/paraglide/runtime.js'

  /** Each language in its own words. */
  const name = (locale: string) => new Intl.DisplayNames(locale, {type: 'language'}).of(locale)
</script>

<!-- Not a list to choose from: an arrow of the keyboard would already load the page again. -->
{#each locales.filter(locale => locale !== getLocale()) as locale (locale)}
  <button class="link" lang={locale} onclick={() => void setLocale(locale)}>{name(locale)}</button>
{/each}

<style>
  button {
    height: 24px;
    font-size: 12px;
    font-weight: 400;
    text-transform: capitalize;
    color: var(--muted);
  }
  button:hover {
    color: var(--text);
  }
</style>
