<script lang="ts">
  import TriangleAlert from '@lucide/svelte/icons/triangle-exclamation-point'
  import type {ListedIssue} from '#lib/api/schemas.ts'
  import {isSlowdown, typeName} from '#lib/issues.ts'
  import {m} from '#lib/paraglide/messages.js'
  import ErrorIcon from './ErrorIcon.svelte'

  let {issue}: {issue: ListedIssue} = $props()
  let slowdown = $derived(isSlowdown(issue))
</script>

<span class={['type', slowdown ? 'warned' : 'red']}>
  {#if slowdown}<TriangleAlert />{:else}<ErrorIcon />{/if}
  {typeName(issue)}
  {#if issue.reopened}<mark>{m.issue_came_back()}</mark>{/if}
</span>
