<script setup lang="ts">
import type { Settings } from '../../../shared/model.js';
import { useText } from '../../localization/locale.js';
// `disabled` shows inherited settings read-only, until the caller turns on its override.
defineProps<{ value: Settings; disabled?: boolean }>();
const t = useText();
</script>
<template>
  <div class="settings-fields" :class="{ disabled }">
    <label class="field"
      >{{ t.Timeout()
      }}<input type="number" v-model.number="value.timeoutMs" :disabled="disabled" /></label
    ><label class="check"
      ><input type="checkbox" v-model="value.followRedirects" :disabled="disabled" />{{
        t.Follow()
      }}</label
    ><label class="check"
      ><input type="checkbox" v-model="value.verifyTls" :disabled="disabled" />{{
        t.VerifyTls()
      }}</label
    >
  </div>
</template>
