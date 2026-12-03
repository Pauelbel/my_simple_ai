<script lang="ts">
  import { onDestroy } from 'svelte'
  import MemorySettings from '../../../plugins/memory/MemorySettings.svelte'
  import { MemoryPlugin } from '../../../plugins/memory/index'
  const memory = new MemoryPlugin(localStorage)
  memory.setEnabled(true)
  onDestroy(() => memory.setEnabled(false))
</script>

<div class="settings-content"><MemorySettings plugin={memory} /></div>