<script lang="ts">
  import AutotestsPreview from '../../../plugins/autotests/AutotestsPreview.svelte'
  async function runDemo() {
    const response = await fetch('/__msa-dev/autotests', {
      method: 'POST', headers: { 'x-msa-dev': 'autotests' },
    })
    return await response.json()
  }
</script>

<div class="settings-content"><AutotestsPreview {runDemo} /></div>