<script lang="ts">
  import {number} from '#lib/format.ts'
  import ErrorIcon from './ErrorIcon.svelte'

  let {count}: {count: number} = $props()
</script>

<td class={count ? 'red' : 'none'}>
  {#if count}<ErrorIcon />{/if}{number(count)}
</td>
