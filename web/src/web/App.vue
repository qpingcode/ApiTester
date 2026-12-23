<script setup lang="ts">
import {provide, ref} from 'vue';
import {useWorkspace} from './features/workspace/useWorkspace.js';
import {WorkspaceKey} from './features/workspace/context.js';
import Sidebar from './features/sidebar/Sidebar.vue';
import SplitPane from './components/layout/SplitPane.vue';
import RequestResponseSplit from './components/layout/RequestResponseSplit.vue';
import EnvironmentBar from './features/workspace/EnvironmentBar.vue';
import RequestTabs from './features/request/RequestTabs.vue';
import RequestEditor from './features/request/RequestEditor.vue';
import ResponsePanel from './features/response/ResponsePanel.vue';
import RunResults from './features/runs/RunResults.vue';
import WorkspaceDialogs from './features/workspace/WorkspaceDialogs.vue';
import Icon from './components/common/Icon.vue';
import IconButton from './components/common/IconButton.vue';
import {notification} from './services/rpc.js';
import ThemeToggle from '../bus/ThemeToggle.vue';
import WindowControls from '../bus/WindowControls.vue';

const controller = useWorkspace();
provide(WorkspaceKey, controller);
const {t, workspaceReady, workspaceLoadFailed, loadWorkspace, tab, runnerActive, notificationText, sidebarWidth, requestPercent} = controller;
const responseMaximized = ref(false);
</script>
<template>
  <div v-if="!workspaceReady" class="workspace-overlay" role="status" aria-live="polite">
    <div class="workspace-overlay-card">
      <span v-if="!workspaceLoadFailed" class="workspace-loading-spinner" aria-hidden="true"/>
      <p>{{ workspaceLoadFailed ? t.WorkspaceLoadFailed() : t.WorkspaceLoading() }}</p>
      <button v-if="workspaceLoadFailed" class="primary" @click="loadWorkspace">{{ t.Retry() }}</button>
    </div>
  </div>
  <main class="app-shell" :inert="!workspaceReady" :aria-busy="!workspaceReady">
    <header class="app-header">
      <div class="header-actions">
        <div class="app-brand">
          <span class="app-brand-mark" aria-hidden="true">
            <svg viewBox="0 0 16 16"><path d="M5 4 1.5 8 5 12M11 4l3.5 4-3.5 4M9.5 2.5l-3 11"/></svg>
          </span>
          <span class="app-brand-name">{{ t.Name() }}</span>
        </div>
        <span class="header-divider" aria-hidden="true"/>
        <EnvironmentBar/>
      </div>
      <div class="title-bar-trailing">
        <ThemeToggle/>
        <WindowControls/>
      </div>
    </header>
    <SplitPane v-model:width="sidebarWidth"
    >
      <template #sidebar>
        <Sidebar/>
      </template>
      <section class="workspace">
        <RequestTabs/>
        <RunResults v-if="runnerActive"/>
        <RequestResponseSplit v-else v-model:percent="requestPercent" :response-maximized="responseMaximized">
          <template #request>
            <RequestEditor v-if="tab"/>
            <div v-else class="empty-state">
              <Icon name="terminal"/>
              <h2>{{ t.Ready() }}</h2>
              <p>{{ t.Subtitle() }}</p>
            </div>
          </template>
          <section class="response" :aria-busy="!!tab?.running">
            <div
                v-if="tab?.running"
                class="response-loading"
                role="progressbar"
                :aria-label="t.Running({ name: tab.request.name })"
            ><span/></div>
            <ResponsePanel
                v-if="tab"
                :key="tab.runId"
                :result="tab.result"
                :run-id="tab.runId"
                :index="0"
                :request-id="tab.request.id"
                :request-name="tab.request.name"
                maximizable
                :maximized="responseMaximized"
                @toggle-maximized="responseMaximized = !responseMaximized"
            >
              <template #empty>
                <div class="empty-response">
                  <Icon name="inbox"/>
                  <p>{{ tab.running ? t.Running({name: tab.request.name}) : t.NoResults() }}</p>
                </div>
              </template>
            </ResponsePanel>
            <div v-else class="empty-response">
              <Icon name="inbox"/>
              <p>{{ t.NoResults() }}</p>
            </div>
          </section>
        </RequestResponseSplit>
      </section
      >
    </SplitPane>
  </main>
  <WorkspaceDialogs/>
  <div v-if="notificationText" id="toast" role="status" aria-live="polite">
    {{
      notificationText
    }}
    <IconButton icon="close" :label="t.Close()" @click="notification = ''"/>
  </div>
</template>
