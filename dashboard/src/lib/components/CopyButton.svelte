<script lang="ts">
  import Copy from '@lucide/svelte/icons/copy'
  import type {Attachment} from 'svelte/attachments'
  import {m} from '#lib/paraglide/messages.js'

  // The text is only written on a click.
  let {text}: {text: () => string} = $props()
  let done = $state(false)
  let refused = $state('')

  async function copy() {
    const content = text()
    done = false
    refused = ''
    try {
      await navigator.clipboard.writeText(content)
      done = true
    } catch {
      // From another machine and without HTTPS, a browser does not open the clipboard to a page.
      refused = content
    }
  }
  const select: Attachment<HTMLTextAreaElement> = area => {
    area.focus()
    area.select()
  }
</script>

<button class="plain" onclick={copy}><Copy />{m.copy()}</button>
<div role="status">{done ? m.copy_done() : ''}</div>
{#if refused}
  <label>
    {m.copy_refused()}
    <textarea readonly rows="8" value={refused} {@attach select}></textarea>
  </label>
{/if}

<style>
  label {
    flex-basis: 100%;
    font-size: 13px;
    color: var(--muted);
  }
  textarea {
    display: block;
    width: 100%;
    margin-top: 6px;
    padding: 8px 12px;
    font:
      12px/1.5 ui-monospace,
      monospace;
    color: var(--text);
    background: var(--page);
    border: 1px solid var(--field);
    border-radius: 6px;
  }
</style>
