<script setup>
// 播放设置抽屉：默认收起，视频区域因此保持最大。
//
// 手机上从底部弹出，桌面（lg）变成右下角浮层；四组内容分别是画面参数
//（帧率/清晰度/倍速/背景暗化与其他显示开关）、声音（音乐音量与打击音）、
// Mod 与运行日志。
import LegacySkinButton from './LegacySkinButton.vue';
import { computed, ref } from 'vue';
import ChipGroup from './ChipGroup.vue';
import RendererSettings from './RendererSettings.vue';
import {
  activeDaToken,
  clearSkinFile,
  commitDa,
  daVisible,
  FPS_CHOICES,
  modTokens,
  RESOLUTIONS,
  selectSkinFile,
  setBackgroundDim,
  setBackgroundVideo,
  setBeatmapHitsound,
  setBeatmapSkinOverride,
  setDaValue,
  setFps,
  setHitsoundVolume,
  setHitEffects,
  setShowHitFlash,
  setResolution,
  setShowCatcher,
  setShowCursor,
  setShowFps,
  setSheetOpen,
  setSpeed,
  setStoryboard,
  setVolume,
  SPEED_MAX,
  SPEED_MIN,
  state,
  toggleMod,
} from '../preview.js';

const fpsOptions = FPS_CHOICES.map((value) => ({ value, label: `${value} FPS` }));
const resolutionOptions = Object.entries(RESOLUTIONS).map(([key]) => ({ value: key, label: `${key}P` }));
const hasLogs = computed(() => state.playLogs.length > 0);
const skinError = ref('');
// 滑杆用 0–100 的整数，显示与值域都按百分比呈现。
const volumePercent = computed(() => Math.round(state.volume * 100));
const hitsoundPercent = computed(() => Math.round(state.hitsoundVolume));

const chipClass = (active) => (active
  ? 'border-[#ff5f45] bg-[#ff5f45]/15 text-white'
  : 'border-neutral-700 bg-neutral-900 text-neutral-300 hover:border-neutral-500');

async function onSkinChange(event) {
  skinError.value = '';
  const file = event.target.files?.[0];
  event.target.value = '';
  if (!file) return;
  try { await selectSkinFile(file); }
  catch (error) { skinError.value = String(error?.message ?? error); }
}

function removeSkin() {
  skinError.value = '';
  try { clearSkinFile(); }
  catch (error) { skinError.value = String(error?.message ?? error); }
}
</script>

<template>
  <div v-if="state.sheetOpen" class="fixed inset-0 z-40">
    <div class="absolute inset-0 bg-black/60" @click="setSheetOpen(false)" />

    <div
      class="settings-scroll absolute inset-x-0 bottom-0 max-h-[80dvh] overflow-y-auto rounded-t-2xl border-t border-neutral-800 bg-[#111419] px-4 pt-3 pb-6 shadow-2xl
             lg:inset-x-auto lg:right-4 lg:bottom-4 lg:max-h-[72dvh] lg:w-[380px] lg:rounded-2xl lg:border"
    >
      <div class="mx-auto mb-4 h-1 w-10 rounded-full bg-neutral-700 lg:hidden" />

      <section class="mb-5 grid gap-3">
        <h2 class="text-[11px] tracking-[.14em] text-neutral-500 uppercase">画面</h2>
        <RendererSettings />
        <div class="grid grid-cols-[52px_minmax(0,1fr)] items-center gap-2">
          <span class="text-xs text-neutral-400">皮肤</span>
          <div class="flex min-w-0 flex-wrap items-center gap-1.5">
            <LegacySkinButton @error="skinError = $event" />
            <label class="shrink-0 cursor-pointer rounded-md border border-neutral-700 bg-neutral-900 px-2.5 py-1 text-xs text-neutral-300 transition hover:border-neutral-500">
              选择 .osk
              <input type="file" accept=".osk" class="sr-only" @change="onSkinChange($event)">
            </label>
            <span v-if="state.skinName" class="min-w-0 truncate text-[11px] text-neutral-500" :title="state.skinName">{{ state.skinName }}</span>
            <button v-if="state.skinName" type="button" class="shrink-0 rounded-md border border-neutral-700 bg-neutral-900 px-2.5 py-1 text-xs text-neutral-300 transition hover:border-neutral-500" @click="removeSkin()">移除</button>
          </div>
        </div>
        <p v-if="skinError" role="alert" class="m-0 pl-[60px] text-[11px] text-amber-300">{{ skinError }}</p>
        <div class="grid grid-cols-[52px_1fr] items-center gap-2">
          <span class="text-xs text-neutral-400">帧率</span>
          <ChipGroup :model-value="state.fps" :options="fpsOptions" @update:model-value="setFps" />
        </div>
        <div class="grid grid-cols-[52px_1fr] items-center gap-2">
          <span class="text-xs text-neutral-400">清晰度</span>
          <ChipGroup :model-value="state.resolution" :options="resolutionOptions" @update:model-value="setResolution" />
        </div>
        <!-- 倍速是连续滑杆（0.1～3 倍速）：DA 之外的整数档位挡不住细调需求。 -->
        <label class="grid grid-cols-[52px_minmax(0,1fr)_48px] items-center gap-2 text-xs text-neutral-300">
          倍速
          <input
            type="range" :min="SPEED_MIN" :max="SPEED_MAX" step="0.05" class="h-8 w-full cursor-pointer"
            :value="state.speed"
            @input="setSpeed($event.target.value)"
          >
          <output class="text-right font-mono">{{ state.speed.toFixed(2) }}x</output>
        </label>
        <!-- 背景暗化：背景图/背景视频/故事板三层共用的暗化系数，0 = 不暗化。 -->
        <label class="grid grid-cols-[52px_minmax(0,1fr)_48px] items-center gap-2 text-xs text-neutral-300">
          背景暗化
          <input
            type="range" min="0" max="100" step="1" class="h-8 w-full cursor-pointer"
            :value="state.backgroundDim"
            @input="setBackgroundDim($event.target.value)"
          >
          <output class="text-right font-mono">{{ state.backgroundDim }}%</output>
        </label>

        <!-- 「其他」开关按钮，点名称即切换。 -->
        <div class="grid grid-cols-[52px_minmax(0,1fr)] items-center gap-2">
          <span class="text-xs text-neutral-400">其他</span>
          <div class="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              class="rounded-md border px-2.5 py-1 text-xs transition disabled:opacity-40"
              :class="chipClass(state.backgroundVideo)"
              :disabled="!state.videoAvailable"
              :title="state.videoAvailable ? undefined : state.videoStatus"
              @click="setBackgroundVideo(!state.backgroundVideo)"
            >
              背景视频
            </button>
            <button
              type="button"
              class="rounded-md border px-2.5 py-1 text-xs transition disabled:opacity-40"
              :class="chipClass(state.storyboard)"
              :disabled="!state.storyboardAvailable"
              :title="state.storyboardAvailable ? undefined : state.storyboardStatus"
              @click="setStoryboard(!state.storyboard)"
            >
              故事板
            </button>
            <button
              type="button"
              class="rounded-md border px-2.5 py-1 text-xs transition"
              :class="chipClass(state.hitsoundBeatmap)"
              @click="setBeatmapHitsound(!state.hitsoundBeatmap)"
            >
              谱面打击音
            </button>
            <button
              type="button"
              class="rounded-md border px-2.5 py-1 text-xs transition"
              :class="chipClass(state.beatmapSkinOverride)"
              @click="setBeatmapSkinOverride(!state.beatmapSkinOverride)"
            >
              谱面皮肤
            </button>
            <button
              type="button"
              class="rounded-md border px-2.5 py-1 text-xs transition"
              :class="chipClass(state.showFps)"
              @click="setShowFps(!state.showFps)"
            >
              帧率显示
            </button>
            <template v-if="state.modeKey === 'standard' && !state.replayActive">
              <button type="button" class="rounded-md border px-2.5 py-1 text-xs transition"
                :class="chipClass(state.showCursor)" :aria-pressed="state.showCursor"
                @click="setShowCursor(!state.showCursor)">光标</button>
              <button type="button" class="rounded-md border px-2.5 py-1 text-xs transition"
                :class="chipClass(state.hitLighting)" :aria-pressed="state.hitLighting"
                @click="setHitEffects(!state.hitLighting, state.hitAnimations)">击打闪光</button>
              <button type="button" class="rounded-md border px-2.5 py-1 text-xs transition"
                :class="chipClass(state.hitAnimations)" :aria-pressed="state.hitAnimations"
                @click="setHitEffects(state.hitLighting, !state.hitAnimations)">击打动画</button>
            </template>
            <button v-if="state.modeKey === 'mania' && !state.replayActive" type="button"
              class="rounded-md border px-2.5 py-1 text-xs transition"
              :class="chipClass(state.showHitFlash)" :aria-pressed="state.showHitFlash"
              @click="setShowHitFlash(!state.showHitFlash)">击打闪光</button>
            <button
              v-if="state.modeKey === 'catch' && !state.replayActive"
              type="button"
              class="rounded-md border px-2.5 py-1 text-xs transition"
              :class="chipClass(state.showCatcher)"
              :aria-pressed="state.showCatcher"
              @click="setShowCatcher(!state.showCatcher)"
            >
              自动接盘
            </button>
          </div>
        </div>
        <!-- 开关不可用时的原因说明（可用的开关没有这段）。 -->
        <p v-if="state.videoStatus || state.storyboardStatus" class="m-0 pl-[60px] text-[11px] text-neutral-500">
          <span v-if="state.videoStatus">{{ state.videoStatus }}</span>
          <span v-if="state.videoStatus && state.storyboardStatus">；</span>
          <span v-if="state.storyboardStatus">{{ state.storyboardStatus }}</span>
        </p>
      </section>

      <section class="mb-5 grid gap-3">
        <h2 class="text-[11px] tracking-[.14em] text-neutral-500 uppercase">声音</h2>
        <label class="grid grid-cols-[52px_minmax(0,1fr)_44px] items-center gap-2 text-xs text-neutral-300">
          音量
          <input
            type="range" min="0" max="100" step="1" class="h-8 w-full cursor-pointer"
            :value="volumePercent"
            @input="setVolume(Number($event.target.value) / 100)"
          >
          <output class="text-right font-mono">{{ volumePercent }}%</output>
        </label>

        <!-- 打击音与音乐音量相互独立；没有单独的开关，滑杆拉到 0 就是关闭。 -->
        <label class="grid grid-cols-[52px_minmax(0,1fr)_44px] items-center gap-2 text-xs text-neutral-300">
          打击音
          <input
            type="range" min="0" max="100" step="1" class="h-8 w-full cursor-pointer"
            :value="hitsoundPercent"
            @input="setHitsoundVolume($event.target.value)"
          >
          <output class="text-right font-mono">{{ hitsoundPercent }}%</output>
        </label>
        <p v-if="state.hitsoundStatus" class="m-0 text-[11px] text-neutral-500">{{ state.hitsoundStatus }}</p>
      </section>

      <section v-if="!state.replayActive" class="mb-5">
        <h2 class="mb-2 text-[11px] tracking-[.14em] text-neutral-500 uppercase">Mod</h2>
        <div class="flex flex-wrap gap-1.5">
          <button
            v-for="token in modTokens"
            :key="token"
            type="button"
            class="rounded-md border px-2.5 py-1 text-xs transition"
            :class="chipClass(state.mods.includes(token))"
            :title="token === 'DA' ? 'Difficulty Adjust（可调 AR / CS）' : undefined"
            @click="toggleMod(token)"
          >
            {{ token }}
          </button>
        </div>

        <div v-if="daVisible" class="mt-3 grid gap-3 rounded-lg border border-dashed border-neutral-700 bg-[#0f1319] p-3">
          <p class="m-0 text-[11px] text-neutral-500">DA 参数（{{ activeDaToken() }}）</p>
          <label class="grid grid-cols-[24px_minmax(0,1fr)_44px] items-center gap-2 text-xs text-neutral-300">
            AR
            <input
              type="range" min="-10" max="11" step="0.1" class="h-8 w-full cursor-pointer"
              :value="state.daAr"
              @input="setDaValue('ar', $event.target.value)"
              @change="commitDa()"
            >
            <output class="text-right font-mono">{{ state.daAr.toFixed(1) }}</output>
          </label>
          <label class="grid grid-cols-[24px_minmax(0,1fr)_44px] items-center gap-2 text-xs text-neutral-300">
            CS
            <input
              type="range" min="0" max="11" step="0.1" class="h-8 w-full cursor-pointer"
              :value="state.daCs"
              @input="setDaValue('cs', $event.target.value)"
              @change="commitDa()"
            >
            <output class="text-right font-mono">{{ state.daCs.toFixed(1) }}</output>
          </label>
        </div>
      </section>

      <section>
        <h2 class="mb-2 text-[11px] tracking-[.14em] text-neutral-500 uppercase">
          运行日志 <span v-if="!hasLogs" class="tracking-normal normal-case">（暂无）</span>
        </h2>
        <pre
          v-if="hasLogs"
          class="m-0 max-h-52 overflow-auto rounded-lg bg-[#0f1319] p-3 font-mono text-[11px] leading-relaxed whitespace-pre-wrap text-[#ff9d8a]"
        >{{ state.playLogs.join('\n') }}</pre>
      </section>
    </div>
  </div>
</template>

<style scoped>
.settings-scroll {
  color-scheme: dark;
}

.settings-scroll::-webkit-scrollbar {
  width: 8px;
}

.settings-scroll::-webkit-scrollbar-track {
  margin-block: 14px;
  background: transparent;
}

.settings-scroll::-webkit-scrollbar-thumb {
  border: 2px solid #111419;
  border-radius: 999px;
  background: #4b515b;
}

.settings-scroll::-webkit-scrollbar-thumb:hover {
  background: #737b88;
}

.settings-scroll::-webkit-scrollbar-thumb:active {
  background: #ff5f45;
}

.settings-scroll::-webkit-scrollbar-button {
  display: none;
}

@supports not selector(::-webkit-scrollbar) {
  .settings-scroll {
    scrollbar-width: thin;
    scrollbar-color: #4b515b transparent;
  }
}
</style>
