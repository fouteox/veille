<script lang="ts">
  import type {Snippet} from 'svelte'
  import {page} from '$app/state'
  import {link} from '#lib/links.ts'
  import {periodOf} from '#lib/period.ts'

  // Null when no issue gathers what is shown: it stays a text.
  let {id, children}: {id: number | null; children: Snippet} = $props()
</script>

{#if id === null}
  {@render children()}
{:else}
  <a href={link(page.url, `/issues/${id}`, {period: periodOf(page.url)})}>
    {@render children()}
  </a>
{/if}
