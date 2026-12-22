<script setup lang="ts">
import {ref, watch} from 'vue';
import {useText} from '../../localization/locale.js';

const DefaultRequestPercent = 50;
const MinimumRequestPercent = 15;
const MaximumRequestPercent = 85;
const KeyboardResizeStep = 5;
const PercentScale = 100;
const SeparatorHeight = 5;
const root = ref<HTMLElement | null>(null);
const dragging = ref(false);
const t = useText();
// The saved split comes in through v-model:percent and is reported back when a resize ends.
const props = defineProps<{responseMaximized?: boolean; percent?: number}>();
const emit = defineEmits<{'update:percent': [value: number]}>();
const requestPercent = ref(clamp(props.percent ?? DefaultRequestPercent));
let startY = 0;
let startPercent = DefaultRequestPercent;

function clamp(value: number) {
  return Math.min(MaximumRequestPercent, Math.max(MinimumRequestPercent, value));
}

watch(() => props.percent, value => {
  if (value !== undefined && !dragging.value) requestPercent.value = clamp(value);
});

function setPercent(value: number) {
  requestPercent.value = clamp(value);
}

function commit() {
  if (requestPercent.value !== props.percent) emit('update:percent', requestPercent.value);
}

function end() {
  if (!dragging.value) return;
  dragging.value = false;
  commit();
}

function reset() {
  requestPercent.value = DefaultRequestPercent;
  commit();
}

function begin(event: PointerEvent) {
  if (event.button !== 0) return;
  event.preventDefault();
  startY = event.clientY;
  startPercent = requestPercent.value;
  dragging.value = true;
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
}

function resize(event: PointerEvent) {
  const height = root.value?.clientHeight;
  if (dragging.value && height) {
    setPercent(startPercent + (event.clientY - startY) / height * PercentScale);
  }
}

function keyboard(event: KeyboardEvent) {
  if (!['ArrowUp', 'ArrowDown', 'Home', 'End'].includes(event.key)) return;
  event.preventDefault();
  setPercent(event.key === 'Home' ? MinimumRequestPercent
      : event.key === 'End' ? MaximumRequestPercent
          : requestPercent.value + (event.key === 'ArrowUp' ? -KeyboardResizeStep : KeyboardResizeStep));
  commit();
}
</script>
<template>
  <div ref="root" class="request-response-split"
       :class="{ 'resizing-vertical': dragging, 'response-maximized': responseMaximized }"
       :style="{ gridTemplateRows: responseMaximized
       ? 'auto minmax(0, 1fr)'
       : `${requestPercent}fr ${SeparatorHeight}px ${PercentScale - requestPercent}fr` }">
    <div class="request-pane">
      <slot name="request"/>
    </div>
    <div v-show="!responseMaximized" class="response-splitter" role="separator" aria-orientation="horizontal"
         :aria-label="t.ResizeRequestResponse()" :title="t.ResizeRequestResponse()"
         :aria-valuemin="MinimumRequestPercent" :aria-valuemax="MaximumRequestPercent"
         :aria-valuenow="requestPercent" tabindex="0"
         @pointerdown="begin" @pointermove="resize" @pointerup="end"
         @pointercancel="end" @lostpointercapture="end"
         @keydown="keyboard" @dblclick="reset"></div>
    <div class="workspace-scroll">
      <slot/>
    </div>
  </div>
</template>
