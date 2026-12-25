<script lang="ts">
  import {page} from '$app/state'
  import Screen from '#lib/components/Screen.svelte'
  import {m} from '#lib/paraglide/messages.js'
  import {sectionOf} from '#lib/screens.ts'
  import {trail} from '#lib/trail.svelte.ts'

  // Only an issue and a trace are opened from another screen.
  let back = $derived(page.params.id === undefined ? undefined : trail.back)
</script>

<Screen
  title={sectionOf(page.url.pathname)?.title() ?? m.error_title()}
  {back}
  periods={page.route.id !== null && back === undefined && page.route.id !== '/(screens)/issues'}
>
  <p role="alert">{page.error?.message}</p>
</Screen>
