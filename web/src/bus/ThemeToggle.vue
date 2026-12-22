<script setup lang="ts">
// Sun · switch · moon: toggles between the light and dark themes and remembers the choice.
import {computed, ref} from 'vue';
import {applyTheme, savedTheme, type Theme} from './theme.js';
import {bus} from '../web/localization/i18n.js';

const theme = ref<Theme>(savedTheme());
const dark = computed(() => theme.value === 'dark');
const label = computed(() => bus.i18n.language.startsWith('zh') ? '深色主题' : 'Dark theme');

function toggle() {
  theme.value = dark.value ? 'light' : 'dark';
  applyTheme(theme.value, true);
}
</script>
<template>
  <div class="theme-toggle">
    <svg class="theme-toggle-icon" :class="{ active: !dark }" viewBox="0 0 24 24" aria-hidden="true">
      <circle cx="12" cy="12" r="4"/>
      <path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>
    </svg>
    <button type="button" role="switch" class="theme-toggle-switch" :aria-checked="dark" :aria-label="label"
            :title="label" @click="toggle">
      <span class="theme-toggle-thumb"/>
    </button>
    <svg class="theme-toggle-icon" :class="{ active: dark }" viewBox="0 0 24 24" aria-hidden="true">
      <path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z"/>
    </svg>
  </div>
</template>
