<script setup lang="ts">
import {useWorkspaceContext} from '../workspace/context.js';
import SettingsEditor from '../../components/common/SettingsEditor.vue';

const {t, tab, override, inheritedSettings} = useWorkspaceContext();
</script>
<template>
  <div v-if="tab" class="config-content">
    <label class="check"
    ><input
        type="checkbox"
        :checked="!!tab.request.settings"
        @change="override(tab, $event)"
    />{{ t.Override() }}</label
    >
    <SettingsEditor
        :value="tab.request.settings ?? inheritedSettings(tab)"
        :disabled="!tab.request.settings"
    />
  </div>
</template>
