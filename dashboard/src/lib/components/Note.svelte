<script lang="ts">
  import {m} from '#lib/paraglide/messages.js'

  let {text}: {text: string} = $props()
</script>

<details>
  <summary>{m.note_title()}</summary>
  <p>{text}</p>
</details>

<style>
  details {
    margin-top: 20px;
    font-size: 13px;
    color: var(--muted);
  }
  summary {
    cursor: pointer;
  }
  p {
    max-width: 85ch;
  }
</style>
