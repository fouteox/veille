<script lang="ts">
  // "GET /orders": the method, then the path.
  let {label}: {label: string} = $props()
  let space = $derived(label.indexOf(' '))
</script>

<em>{label.slice(0, space)}</em> <code>{label.slice(space + 1)}</code>
