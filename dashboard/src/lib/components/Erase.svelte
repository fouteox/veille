<script lang="ts">
  import {goto, invalidate} from '$app/navigation'
  import {page} from '$app/state'
  import {advice} from '#lib/api/advice.ts'
  import {erase} from '#lib/api/client.ts'
  import {m} from '#lib/paraglide/messages.js'

  interface Props {
    /** Its address in the API. */
    what: string
    title: string
    about: string
    /** The screen to go to once it is gone. */
    next: string
  }
  let {what, title, about, next}: Props = $props()
  const uid = $props.id()
  let dialog = $state<HTMLDialogElement>()
  let busy = $state(false)
  let failure = $state('')

  function ask() {
    failure = ''
    dialog?.showModal()
  }

  async function confirm() {
    const {url} = page
    busy = true
    failure = ''
    try {
      await erase(url, what)
      // The reader may have left in the meantime. Nothing goes back to what is gone.
      if (page.url.pathname === url.pathname) await goto(next, {replaceState: true})
      // The menu counts the issues to do.
      void invalidate('app:traffic')
    } catch (cause) {
      failure = advice(cause)
      // Closed in the meantime, it would fail in silence.
      if (dialog?.open === false) dialog.showModal()
    } finally {
      busy = false
    }
  }
</script>

<button class="plain" aria-haspopup="dialog" onclick={ask}>{m.erase()}</button>
<dialog bind:this={dialog} aria-labelledby="{uid}-title" aria-describedby="{uid}-about">
  <h2 id="{uid}-title">{title}</h2>
  <p id="{uid}-about">{about}</p>
  <p role="status">{failure}</p>
  <form method="dialog">
    <button>{m.erase_cancel()}</button>
    <button type="button" class="erase" aria-disabled={busy} onclick={() => busy || confirm()}>
      {m.erase()}
    </button>
  </form>
</dialog>

<style>
  .plain {
    font-size: 13px;
  }
  dialog {
    width: 440px;
    max-width: calc(100vw - 32px);
    padding: 20px;
    color: var(--text);
    background: var(--page);
    border: 1px solid var(--field);
    border-radius: 8px;
  }
  dialog::backdrop {
    background: var(--page);
    opacity: 0.8;
  }
  h2 {
    display: block;
    margin: 0 0 8px;
    font-size: 16px;
    font-weight: 600;
    color: var(--text);
  }
  p {
    margin: 0;
  }
  [role='status'] {
    margin-top: 8px;
    color: var(--danger);
  }
  form {
    display: flex;
    justify-content: end;
    gap: 8px;
    margin-top: 16px;
  }
  @media (max-width: 640px) {
    form button {
      height: 44px;
    }
  }
  .erase {
    color: var(--danger);
    border-color: currentColor;
    font-weight: 600;
  }
</style>
