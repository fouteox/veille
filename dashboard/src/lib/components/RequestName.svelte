<script lang="ts">
  // "GET /orders": the method, then the path. A name without a space has no method.
  let {label}: {label: string} = $props()
  let space = $derived(label.indexOf(' ') + 1)
</script>

<em>{label.slice(0, space)}</em> <code>{label.slice(space)}</code>
