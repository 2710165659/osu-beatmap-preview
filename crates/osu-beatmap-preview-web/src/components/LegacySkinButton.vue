<script setup>
import { selectLegacySkin, state } from '../preview.js';

const emit = defineEmits(['error']);
async function select() {
  emit('error', '');
  try { await selectLegacySkin(); }
  catch (error) { emit('error', String(error?.message ?? error)); }
}
</script>

<template>
  <button
    type="button"
    class="shrink-0 rounded-md border px-2.5 py-1 text-xs transition disabled:cursor-default"
    :class="state.legacySkin ? 'border-[#ff5f45] bg-[#ff5f45]/15 text-white' : 'border-neutral-700 bg-neutral-900 text-neutral-300 hover:border-neutral-500'"
    :disabled="state.loading || state.skinSelecting || state.legacySkin"
    :aria-pressed="state.legacySkin"
    @click="select"
  >使用 Legacy 皮肤</button>
</template>
