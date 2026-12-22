<script setup lang="ts">
// Minimize / maximize / close for the frameless desktop window. The app header doubles as the
// title bar: dragging its empty space moves the window and double-clicking it toggles maximize.
// Hidden in a normal browser (`--serve`), where wry's `window.ipc` does not exist.
import {computed, onBeforeUnmount, onMounted, ref} from 'vue';
import {bus} from '../web/localization/i18n.js';

type Ipc = {postMessage(message: string): void};
const ipc = (window as unknown as {ipc?: Ipc}).ipc;
const maximized = ref(false);
const zh = computed(() => bus.i18n.language.startsWith('zh'));
const labels = computed(() => zh.value
    ? {minimize: '最小化', maximize: '最大化', restore: '还原', close: '关闭'}
    : {minimize: 'Minimize', maximize: 'Maximize', restore: 'Restore', close: 'Close'});
const InteractiveSelector = 'button, input, select, textarea, summary, details, a, label, [role="menu"], .menu-popover';
let header: HTMLElement | null = null;

function send(message: string) {
  ipc?.postMessage(message);
}

function onHeaderMouseDown(event: MouseEvent) {
  if (event.button !== 0 || (event.target as Element).closest(InteractiveSelector)) return;
  event.preventDefault();
  send(event.detail === 2 ? 'toggle-maximize' : 'drag');
}

onMounted(() => {
  if (!ipc) return;
  document.documentElement.classList.add('app-window');
  (window as unknown as {__apiTesterWindowState?: (state: {maximized: boolean}) => void})
      .__apiTesterWindowState = state => maximized.value = state.maximized;
  header = document.querySelector<HTMLElement>('.app-header');
  header?.addEventListener('mousedown', onHeaderMouseDown);
  send('state');
});
onBeforeUnmount(() => header?.removeEventListener('mousedown', onHeaderMouseDown));
</script>
<template>
  <div v-if="ipc" class="window-controls">
    <button type="button" class="window-control" :aria-label="labels.minimize" :title="labels.minimize"
            @click="send('minimize')">
      <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5h10"/></svg>
    </button>
    <button type="button" class="window-control" :aria-label="maximized ? labels.restore : labels.maximize"
            :title="maximized ? labels.restore : labels.maximize" @click="send('toggle-maximize')">
      <svg v-if="maximized" viewBox="0 0 10 10" aria-hidden="true"><path d="M2.5 2.5V.5h7v7h-2M.5 2.5h7v7h-7z"/></svg>
      <svg v-else viewBox="0 0 10 10" aria-hidden="true"><path d="M.5.5h9v9h-9z"/></svg>
    </button>
    <button type="button" class="window-control window-close" :aria-label="labels.close" :title="labels.close"
            @click="send('close')">
      <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 0l10 10M10 0 0 10"/></svg>
    </button>
  </div>
</template>
