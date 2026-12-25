<script setup>
// 加载页显式区分普通预览与回放，谱面文本和媒体包始终是独立的可选输入。
import LegacySkinButton from './LegacySkinButton.vue';
import { reactive, watch } from 'vue';
import ReplayInput from './ReplayInput.vue';
import {
  CONVERT_MODES, backToLoad, clearLocalFile, clearSkinFile, loadPreview, progressDetail, progressLabel,
  progressPercent, selectLocalFile, selectSkinFile, setPreviewType, state, replayRequested,
  checkRenderer, GPU_CHECK_URL,
} from '../preview.js';

const errors = reactive({ osu: '', osz: '', osk: '' });
const fileInputs = {};
const fileKinds = ['osu', 'osz', 'osk'];
const fileNameFields = { osu: 'localOsuName', osz: 'localOszName', osk: 'skinName' };
const fileName = (kind) => state[fileNameFields[kind]];
// 输入被外部清空时同步清空原生输入框, 避免文件名与实际字节不一致.
for (const kind of fileKinds) {
  watch(() => state[fileNameFields[kind]], (name) => {
    if ((!name || kind === 'osk') && fileInputs[kind]) fileInputs[kind].value = '';
  });
}

function clearKind(kind) {
  if (kind === 'osk') clearSkinFile();
  else clearLocalFile(kind);
}

async function onFileChange(kind, event) {
  errors[kind] = '';
  const file = event.target.files?.[0];
  if (!file) { clearKind(kind); return; }
  try {
    if (kind === 'osk') await selectSkinFile(file);
    else await selectLocalFile(kind, file);
  }
  catch (error) {
    if (kind !== 'osk') clearKind(kind);
    errors[kind] = String(error?.message ?? error);
    event.target.value = '';
  }
}

function removeFile(kind) {
  clearKind(kind);
  errors[kind] = '';
  if (fileInputs[kind]) fileInputs[kind].value = '';
}
</script>

<template>
  <section class="min-h-0 flex-1 overflow-auto">
    <div class="mx-auto w-full max-w-[720px] px-5 pt-[9vh] pb-10 sm:px-7">
      <div class="mb-9 flex items-center gap-3.5">
        <img src="/logo.svg" alt="osu! Beatmap Preview" width="48" height="48" class="h-12 w-12 shrink-0">
        <div>
          <small class="text-[10px] tracking-[.16em] text-[#ff5f45]">LOCAL RENDER ENGINE</small>
          <h1 class="m-0 text-[26px] leading-tight font-bold text-white">{{ replayRequested ? '回放预览' : '谱面预览' }}</h1>
        </div>
      </div>

      <div class="mb-6 grid grid-cols-2 gap-1 rounded-lg border border-neutral-800 bg-neutral-950 p-1" role="group" aria-label="预览模式">
        <button v-for="item in [{ type: 'osu', label: '谱面预览' }, { type: 'osr', label: '回放预览' }]" :key="item.type"
          type="button" :aria-pressed="state.previewType === item.type" :disabled="state.loading"
          class="rounded-md px-3 py-2.5 text-sm font-bold transition-colors disabled:opacity-60"
          :class="state.previewType === item.type ? 'bg-[#ff5f45] text-white' : 'text-neutral-400 hover:bg-neutral-800 hover:text-white'"
          @click="setPreviewType(item.type)">{{ item.label }}</button>
      </div>

      <div v-if="state.gpuStatus === 'unavailable'" role="status" aria-live="polite"
        class="mb-6 rounded-md border border-amber-700/60 bg-amber-950/40 p-3 text-xs leading-relaxed text-amber-300">
        <p class="m-0">{{ state.gpuError }}</p>
        <div class="mt-2 flex flex-wrap items-center gap-4">
          <a class="underline" :href="GPU_CHECK_URL" target="_blank" rel="noreferrer">打开 WebGPU 自检</a>
          <button type="button" class="underline" @click="checkRenderer()">重新检测</button>
        </div>
      </div>

      <form class="grid gap-4" @submit.prevent="loadPreview()">
        <ReplayInput v-if="replayRequested" />
        <label v-if="!replayRequested" class="grid gap-2 text-[13px] font-bold text-neutral-300">
          谱面 BID
          <input
            v-model="state.bid"
            inputmode="numeric"
            autocomplete="off"
            placeholder="例如 738063；选择 .osz 时可指定难度"
            class="h-11 rounded-md border border-neutral-700 bg-neutral-900 px-3 text-base font-normal text-white outline-none focus:border-[#ff5f45]"
          >
        </label>

        <label v-if="!replayRequested" class="grid gap-2 text-[13px] font-bold text-neutral-300">
          转谱
          <select
            v-model="state.convert"
            class="h-11 rounded-md border border-neutral-700 bg-neutral-900 px-3 text-base font-normal text-white outline-none focus:border-[#ff5f45]"
          >
            <option value="">原模式</option>
            <option v-for="mode in CONVERT_MODES" :key="mode" :value="mode">{{ mode }}</option>
          </select>
        </label>

        <div class="flex items-center gap-3 text-[11px] tracking-wider text-neutral-600 select-none">
          <span class="h-px flex-1 bg-neutral-800"></span>
          可选本地资源
          <span class="h-px flex-1 bg-neutral-800"></span>
        </div>

        <div class="grid min-w-0 gap-3 sm:grid-cols-2">
          <div v-for="kind in fileKinds" :key="kind" class="grid min-w-0 content-start gap-2" :class="{ 'sm:col-span-2': kind === 'osk' }">
            <label class="grid min-w-0 gap-2 text-[13px] font-bold text-neutral-300">
              {{ kind === 'osu' ? '谱面文件 .osu (可选)' : kind === 'osz' ? '媒体包 .osz (可选)' : '皮肤文件 .osk (可选)' }}
              <input :ref="(element) => { fileInputs[kind] = element; }" type="file" :accept="`.${kind}`"
                :disabled="state.loading"
                class="block w-full min-w-0 rounded-md border border-neutral-700 bg-neutral-900 px-3 py-2.5 text-[13px] font-normal text-neutral-400 file:mr-2 file:h-7 file:rounded file:border-0 file:bg-neutral-800 file:px-2 file:text-[12px] file:font-bold file:text-white"
                @change="onFileChange(kind, $event)">
            </label>
            <div v-if="kind === 'osk'" class="flex items-center gap-2">
              <LegacySkinButton @error="errors.osk = $event" />
              <span class="text-[11px] text-neutral-500">内置贴图 · 仅供非商业使用</span>
            </div>
            <p v-if="fileName(kind)" class="m-0 flex min-w-0 items-start gap-2 text-xs text-neutral-400">
              <span class="min-w-0 flex-1 break-all">{{ fileName(kind) }}</span>
              <button type="button" :disabled="state.loading" class="shrink-0 font-bold text-[#ff5f45] hover:underline" @click="removeFile(kind)">移除{{ kind === 'osk' ? '皮肤' : ` .${kind}` }}</button>
            </p>
            <p v-if="errors[kind]" role="alert" class="m-0 text-xs text-red-300">{{ errors[kind] }}</p>
          </div>
        </div>

        <label v-if="!replayRequested && state.localOszName && !state.localOsuName && state.localDifficulties.length" class="grid gap-2 text-[13px] font-bold text-neutral-300">
          难度（本地 .osz）
          <select
            v-model="state.localDifficulty"
            class="h-11 rounded-md border border-neutral-700 bg-neutral-900 px-3 text-base font-normal text-white outline-none focus:border-[#ff5f45]"
          >
            <option v-for="item in state.localDifficulties" :key="item.entry" :value="item.entry">
              {{ item.label }}
            </option>
          </select>
        </label>

        <button
          type="submit"
          :disabled="state.gpuStatus !== 'ready' || state.loading || state.replaySelecting || state.localOsuSelecting || state.localOszSelecting || state.skinSelecting"
          class="h-11 rounded-md bg-[#ff5f45] font-bold text-white transition hover:brightness-105 disabled:opacity-60"
        >
          {{ state.loading ? '加载中...' : '加载预览' }}
        </button>
      </form>

      <div v-if="state.loading" class="mt-5" aria-live="polite">
        <div class="flex items-baseline justify-between gap-3 text-xs text-neutral-400">
          <span class="truncate">{{ progressLabel }}</span>
          <button type="button" class="shrink-0 font-bold text-[#ff5f45] hover:underline" @click="backToLoad()">取消加载</button>
          <span v-if="progressDetail" class="shrink-0 font-mono text-[11px] text-neutral-500">
            {{ progressDetail }}
          </span>
        </div>
        <div class="mt-2 flex items-center gap-2">
          <div class="h-1.5 min-w-0 flex-1 overflow-hidden rounded-full bg-neutral-800">
            <div
              class="h-full rounded-full bg-[#ff5f45] transition-[width] duration-200 ease-out"
              :class="progressPercent === null ? 'w-1/3 animate-pulse' : ''"
              :style="progressPercent === null ? null : { width: `${progressPercent}%` }"
            />
          </div>
          <span v-if="progressPercent !== null" class="w-9 shrink-0 text-right font-mono text-[11px] text-neutral-400">
            {{ progressPercent }}%
          </span>
        </div>
      </div>

      <pre
        v-if="state.loadLogs.length"
        class="mt-5 max-h-32 overflow-auto font-mono text-[12px] leading-relaxed whitespace-pre-wrap text-[#ff9d8a]"
      >{{ state.loadLogs.join('\n') }}</pre>
    </div>
  </section>
</template>
