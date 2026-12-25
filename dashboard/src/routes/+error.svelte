<script lang="ts">
  import {page} from '$app/state'
  import Screen from '#lib/components/Screen.svelte'
  import {m} from '#lib/paraglide/messages.js'
  import {sectionOf} from '#lib/screens.ts'
  import {trail} from '#lib/trail.svelte.ts'

  // An issue was opened from its list, a trace from any screen.
  let back = $derived.by(() => {
    if (page.params.id === undefined) return undefined
    return page.url.pathname.startsWith('/traces/') ? trail.screen : trail.issues
  })
</script>

<Screen
  title={sectionOf(page.url.pathname)?.title() ?? m.error_title()}
  {back}
  periods={page.route.id !== null && back === undefined && page.route.id !== '/(screens)/issues'}
>
  <p role="alert">{page.error?.message}</p>
</Screen>
