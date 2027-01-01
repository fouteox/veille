<script lang="ts">
  import {page} from '$app/state'
  import {UNKNOWN} from '#lib/format.ts'
  import {link} from '#lib/links.ts'
  import {m} from '#lib/paraglide/messages.js'
  import {periodOf} from '#lib/period.ts'

  // Null when no trace was kept.
  let {id}: {id: string | null} = $props()
</script>

<td>
  {#if id === null}
    {UNKNOWN}
  {:else}
    <a href={link(page.url, `/traces/${id}`, {period: periodOf(page.url)})}>
      {m.list_trace()}
    </a>
  {/if}
</td>
