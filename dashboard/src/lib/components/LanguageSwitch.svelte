<script lang="ts">
  import {m} from '#lib/paraglide/messages.js'
  import {getLocale, isLocale, locales, setLocale} from '#lib/paraglide/runtime.js'

  /** Each language in its own words. */
  const name = (locale: string) => new Intl.DisplayNames(locale, {type: 'language'}).of(locale)
</script>

<select
  aria-label={m.language()}
  value={getLocale()}
  onchange={({currentTarget: {value}}) => {
    if (isLocale(value)) void setLocale(value)
  }}
>
  {#each locales as locale (locale)}<option value={locale} lang={locale}>{name(locale)}</option>{/each}
</select>

<style>
  select {
    height: 24px;
    padding: 0 2px;
    font: inherit;
    font-size: 12px;
    text-transform: capitalize;
    color: var(--muted);
    background: transparent;
    border: 0;
    border-radius: 6px;
    cursor: pointer;
  }
  select:hover {
    color: var(--text);
  }
  option {
    color: var(--text);
    background: var(--page);
  }
</style>
