<script setup lang="ts">
// Copy as cURL and Save for the active request, shown at the right end of the URL box.
import {computed} from 'vue';
import {useWorkspaceContext} from '../workspace/context.js';
import IconButton from '../../components/common/IconButton.vue';
import {Routes} from '../../../shared/model.js';
import {notification, rpc} from '../../services/rpc.js';

const {t, tab, workspace, environment, saveTab, dirty, runnerActive} = useWorkspaceContext();
const request = computed(() => runnerActive.value ? undefined : tab.value);

async function copyCurl() {
  const current = request.value;
  if (!current) return;
  const curl = await rpc<string>(Routes.curl, {
    request: current.request,
    collection: workspace.value.collections.find(owner => owner.id === current.collectionId),
    variables: environment.value?.variables || [],
    environmentId: workspace.value.environmentId,
  }).catch(() => undefined);
  if (!curl) return;
  try {
    await navigator.clipboard.writeText(curl);
    notification.value = t.value.Copied();
  } catch (error) {
    notification.value = t.value.CopyFailed();
    console.error(error);
  }
}
</script>
<template>
  <div v-if="request" class="request-tab-actions">
    <IconButton icon="code" :label="t.CopyCurl()" @click="copyCurl"/>
    <IconButton
        class="save-button"
        :class="{ 'has-unsaved-changes': dirty(request) }"
        icon="save"
        :label="t.Save()"
        @click="saveTab(request)"
    />
  </div>
</template>
