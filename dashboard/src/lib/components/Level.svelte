<script lang="ts">
  import {levelName} from '#lib/entries.ts'
  import {levels} from '../../../../protocol/v1.json' with {type: 'json'}

  let {level}: {level: number} = $props()
</script>

<strong class={{red: level >= levels.error, warned: level >= levels.warning && level < levels.error}}>
  {levelName(level)}
</strong>

<style>
  strong {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .red {
    color: var(--danger);
  }
  .warned {
    color: var(--warning);
  }
</style>
