<script lang="ts">
  import {levelName} from '#lib/entries.ts'
  import {levels} from '../../../../protocol/v1.json' with {type: 'json'}

  let {level}: {level: number} = $props()
</script>

<strong class={level >= levels.error ? 'red' : level >= levels.warning ? 'warned' : 'none'}>
  {levelName(level)}
</strong>

<style>
  strong {
    font-size: 12px;
    font-weight: 600;
  }
</style>
