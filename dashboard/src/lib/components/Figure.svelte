<script lang="ts">
  import type {Snippet} from 'svelte'
  import ErrorIcon from './ErrorIcon.svelte'

  let {title, red = false, children}: {title: string; red?: boolean; children: Snippet} = $props()
</script>

<!-- One of the numbers of a `<dl class="figures">`. -->
<div>
  <dt>{title}</dt>
  <dd class={{red}}>
    {#if red}<ErrorIcon />{/if}{@render children()}
  </dd>
</div>
