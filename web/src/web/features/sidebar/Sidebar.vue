<script setup lang="ts">
import {computed, nextTick, onBeforeUnmount, onMounted, ref, watch} from 'vue';
import SidebarContextMenu from './SidebarContextMenu.vue';
import {SidebarMenuKind} from './sidebarMenuTypes.js';
import {useWorkspaceContext} from '../workspace/context.js';
import IconButton from '../../components/common/IconButton.vue';
import CollectionSettings from './CollectionSettings.vue';
import SidebarCollectionNode from './SidebarCollectionNode.vue';
import {requestInsertionIndex, RequestDropKind} from '../../../shared/requestPlacement.js';
import {requestDragScrollDelta} from './requestDragScroll.js';
import Icon from '../../components/common/Icon.vue';
import type {ApiRequest, Collection} from '../../../shared/model.js';
import {collectionMatchesSearch, rootCollections} from '../../../shared/collectionTree.js';
import {collectionKey, keyRange, requestKey, splitKeys} from './sidebarSelection.js';

const RequestDragThresholdPx = 12;
const RequestDragButton = 0;
// On a focused tree row, as in a file manager: F2 renames it and Delete removes it.
const RenameKey = 'F2';
const DeleteKey = 'Delete';
const UndoKey = 'z';

function isPlainKey(event: MouseEvent | KeyboardEvent, key: string): boolean {
  return event instanceof KeyboardEvent && event.key === key
      && !event.shiftKey && !event.ctrlKey && !event.altKey && !event.metaKey;
}

const settingsCollection = ref<Collection>();
/** `count` is how many rows the menu acts on: the whole selection when the row belongs to it. */
const requestMenu = ref<{ request: ApiRequest; owner: Collection; x: number; y: number; trigger: HTMLElement; count: number }>();
const collectionMenu = ref<{ owner: Collection; x: number; y: number; trigger: HTMLElement; count: number }>();

function showCollectionMenu(event: MouseEvent | KeyboardEvent, owner: Collection) {
  const key = collectionKey(owner.id);
  if (isPlainKey(event, RenameKey)) {
    event.preventDefault();
    void startCollectionRename(owner);
    return;
  }
  if (isPlainKey(event, DeleteKey)) {
    event.preventDefault();
    void deleteRows(key).catch(console.error);
    return;
  }
  if (event instanceof KeyboardEvent && event.key !== 'ContextMenu' && !(event.shiftKey && event.key === 'F10')) return;
  event.preventDefault();
  keepOrChoose(key);
  const trigger = (event.currentTarget as HTMLElement).querySelector<HTMLElement>('.collection-title')!;
  const bounds = trigger.getBoundingClientRect();
  requestMenu.value = undefined;
  collectionMenu.value = {
    owner, trigger, count: targetKeys(key).length,
    x: event instanceof MouseEvent ? event.clientX : bounds.left,
    y: event instanceof MouseEvent ? event.clientY : bounds.bottom
  };
}

function showRequestMenu(event: MouseEvent | KeyboardEvent, request: ApiRequest, owner: Collection) {
  const key = requestKey(request.id);
  if (isPlainKey(event, RenameKey)) {
    event.preventDefault();
    void startRequestRename(request);
    return;
  }
  if (isPlainKey(event, DeleteKey)) {
    event.preventDefault();
    void deleteRows(key).catch(console.error);
    return;
  }
  if (event instanceof KeyboardEvent && event.key !== 'ContextMenu' && !(event.shiftKey && event.key === 'F10')) return;
  event.preventDefault();
  keepOrChoose(key);
  const row = event.currentTarget as HTMLElement;
  const trigger = row.querySelector<HTMLElement>('.request-title')!;
  const bounds = trigger.getBoundingClientRect();
  collectionMenu.value = undefined;
  requestMenu.value = {
    request, owner, trigger, count: targetKeys(key).length,
    x: event instanceof MouseEvent ? event.clientX : bounds.left,
    y: event instanceof MouseEvent ? event.clientY : bounds.bottom
  };
}

const {
  t,
  workspace,
  expandedCollectionIds,
  active,
  collectionId,
  search,
  sidebarSearchVisible,
  addCollection,
  createRequest,
  renameCollection,
  duplicateCollection,
  open,
  duplicateRequest,
  renameRequest,
  deleteItems,
  undoDelete,
  relocateRequest,
  openRunner,
  selectCollection,
  revealRequestId,
  sidebarRename,
  sidebarSelect,
} = useWorkspaceContext();
const expanded = expandedCollectionIds;
const renamingRequestId = ref('');
const renamingCollectionId = ref('');
const searchInput = ref<HTMLInputElement | null>(null);

// Hiding the box also clears the filter, so the tree is never filtered by text the user cannot see.
async function toggleSearch() {
  sidebarSearchVisible.value = !sidebarSearchVisible.value;
  if (!sidebarSearchVisible.value) {
    search.value = '';
    return;
  }
  await nextTick();
  searchInput.value?.focus();
}

/** Focuses the tree's rename box, with the current name selected so typing replaces it. */
async function focusRenameInput() {
  await nextTick();
  const input = treeElement.value?.querySelector<HTMLInputElement>('.sidebar-rename-input');
  input?.focus();
  input?.select();
}

/** Whether a rename is ending by Enter or Escape; a click elsewhere has already moved the focus away. */
function renameEndsByKeyboard(): boolean {
  return Boolean(document.activeElement?.classList.contains('sidebar-rename-input'));
}

async function startRequestRename(request: ApiRequest) {
  renamingCollectionId.value = '';
  renamingRequestId.value = request.id;
  await focusRenameInput();
}

async function startCollectionRename(owner: Collection) {
  renamingRequestId.value = '';
  renamingCollectionId.value = owner.id;
  await focusRenameInput();
}

function finishCollectionRename(owner: Collection, value: string | null) {
  if (renamingCollectionId.value !== owner.id) return;
  const byKeyboard = renameEndsByKeyboard();
  renamingCollectionId.value = '';
  if (value !== null) void renameCollection(owner, value).catch(console.error);
  // Put the focus back on the row, so the keyboard keeps working there.
  if (byKeyboard) void nextTick(() => treeElement.value
      ?.querySelector<HTMLElement>(`.collection-heading[data-collection-id="${CSS.escape(owner.id)}"] .collection-title`)?.focus());
}

function finishRequestRename(request: ApiRequest, value: string | null) {
  if (renamingRequestId.value !== request.id) return;
  const byKeyboard = renameEndsByKeyboard();
  renamingRequestId.value = '';
  if (value !== null) void renameRequest(request, value).catch(console.error);
  // Put the focus back on the row, so the keyboard keeps working there.
  if (byKeyboard) void nextTick(() => treeElement.value
      ?.querySelector<HTMLElement>(`.request-title[data-request-id="${CSS.escape(request.id)}"]`)?.focus());
}

type RequestDropTarget = {collectionId: string; requestId?: string; kind: RequestDropKind};
type RequestDragSession = {
  requestId: string;
  pointerId: number;
  startX: number;
  startY: number;
  active: boolean;
  source: HTMLElement;
};

const dragSession = ref<RequestDragSession>();
const dropTarget = ref<RequestDropTarget>();
const treeElement = ref<HTMLElement>();
let dragPointerX = 0;
let dragPointerY = 0;
let dragScrollFrame = 0;
const visibleRootCollections = computed(() =>
    rootCollections(workspace.value.collections)
        .filter(owner => collectionMatchesSearch(workspace.value.collections, owner, search.value)));
const dragRequestId = computed(() => dragSession.value?.active ? dragSession.value.requestId : '');

function expandWithAncestors(id: string | undefined) {
  const next = new Set(expanded.value);
  let owner = workspace.value.collections.find(candidate => candidate.id === id);
  let changed = false;
  while (owner) {
    if (!next.has(owner.id)) {
      next.add(owner.id);
      changed = true;
    }
    owner = workspace.value.collections.find(candidate => candidate.id === owner?.parentId);
  }
  if (changed) expanded.value = next;
}

let selectingCollectionNode = false;
watch(collectionId, id => {
  if (!selectingCollectionNode) expandWithAncestors(id);
}, {immediate: true, flush: 'sync'});

function selectCollectionNode(id: string) {
  selectingCollectionNode = true;
  try {
    selectCollection(id);
  } finally {
    selectingCollectionNode = false;
  }
  toggleCollection(id);
}

function toggleCollection(id: string) {
  const next = new Set(expanded.value);
  next.has(id) ? next.delete(id) : next.add(id);
  expanded.value = next;
}

/**
 * Rows chosen in the tree, by selection key. A plain click chooses one row; Ctrl+click adds or
 * removes a row and Shift+click takes everything from the last chosen row to the clicked one.
 */
const selectedKeys = ref(new Set<string>());
let anchorKey = '';

/** The keys of the rows as they are shown now, top to bottom. */
function shownKeys(): string[] {
  return Array.from(treeElement.value?.querySelectorAll<HTMLElement>('.collection-heading, .request-row') ?? [])
      .map(row => row.classList.contains('request-row')
          ? requestKey(row.dataset.requestId ?? '')
          : collectionKey(row.dataset.collectionId ?? ''));
}

/** The chosen rows that still exist. */
function liveSelection(): Set<string> {
  const live = new Set<string>();
  for (const owner of workspace.value.collections) {
    live.add(collectionKey(owner.id));
    for (const request of owner.requests) live.add(requestKey(request.id));
  }
  return new Set([...selectedKeys.value].filter(key => live.has(key)));
}

/** Applies a click to the selection. True for Ctrl and Shift clicks, which only choose rows. */
function chooseRow(event: MouseEvent, key: string): boolean {
  const adding = event.ctrlKey || event.metaKey;
  if (event.shiftKey && anchorKey) {
    const range = keyRange(shownKeys(), anchorKey, key);
    selectedKeys.value = new Set(adding ? [...selectedKeys.value, ...range] : range);
    return true;
  }
  if (adding) {
    const next = new Set(selectedKeys.value);
    next.has(key) ? next.delete(key) : next.add(key);
    selectedKeys.value = next;
    anchorKey = key;
    return true;
  }
  selectedKeys.value = new Set([key]);
  anchorKey = key;
  return false;
}

/** Opening a menu on a row outside the selection chooses that row alone, as in a file manager. */
function keepOrChoose(key: string) {
  if (liveSelection().has(key)) return;
  selectedKeys.value = new Set([key]);
  anchorKey = key;
}

/** What an action on a row applies to: the whole selection when the row is part of it, else that row. */
function targetKeys(key: string): string[] {
  const live = liveSelection();
  return live.has(key) && live.size > 1 ? [...live] : [key];
}

function clickCollection(id: string, event: MouseEvent) {
  if (!chooseRow(event, collectionKey(id))) selectCollectionNode(id);
}

function clickRequest(request: ApiRequest, owner: Collection, event: MouseEvent) {
  if (!chooseRow(event, requestKey(request.id))) open(request, owner.id);
}

async function deleteRows(key: string) {
  const {collectionIds, requestIds} = splitKeys(targetKeys(key));
  await deleteItems(collectionIds, requestIds);
  selectedKeys.value = liveSelection();
}

/** Ctrl+Z takes back the last delete, unless the keys are being typed into a text box or a dialog is open. */
function onUndoKey(event: KeyboardEvent) {
  if (!(event.ctrlKey || event.metaKey) || event.shiftKey || event.altKey || event.key.toLowerCase() !== UndoKey) return;
  const target = event.target instanceof Element ? event.target : null;
  if (target?.closest('input, textarea, select, [contenteditable]') || document.querySelector('dialog[open]')) return;
  event.preventDefault();
  void undoDelete().catch(console.error);
}

onMounted(() => document.addEventListener('keydown', onUndoKey));
onBeforeUnmount(() => document.removeEventListener('keydown', onUndoKey));

// What an undo brought back is chosen and scrolled into view, so it is clear what returned.
watch(sidebarSelect, async restored => {
  if (!restored) return;
  sidebarSelect.value = undefined;
  // A filter could hide the restored rows.
  search.value = '';
  const collections = workspace.value.collections;
  for (const id of restored.collectionIds) expandWithAncestors(collections.find(owner => owner.id === id)?.parentId);
  for (const id of restored.requestIds) {
    expandWithAncestors(collections.find(owner => owner.requests.some(request => request.id === id))?.id);
  }
  const keys = [...restored.collectionIds.map(collectionKey), ...restored.requestIds.map(requestKey)];
  selectedKeys.value = new Set(keys);
  anchorKey = keys[0] ?? '';
  await nextTick();
  treeElement.value?.querySelector('.multi-selected')?.scrollIntoView({block: 'nearest'});
});

watch(revealRequestId, async id => {
  if (!id) return;
  const owner = workspace.value.collections.find(item => item.requests.some(request => request.id === id));
  expandWithAncestors(owner?.id);
  await nextTick();
  document.querySelector<HTMLElement>(`[data-request-id="${CSS.escape(id)}"]`)?.scrollIntoView({block: 'nearest'});
  revealRequestId.value = '';
});

// A row that was just created goes straight into rename, so its name can be typed in place.
watch(sidebarRename, async target => {
  if (!target) return;
  sidebarRename.value = undefined;
  // A filter could hide the new row, and a hidden row cannot be renamed.
  search.value = '';
  const collections = workspace.value.collections;
  if (target.kind === 'collection') {
    const owner = collections.find(item => item.id === target.id);
    if (!owner) return;
    expandWithAncestors(owner.parentId);
    await startCollectionRename(owner);
  } else {
    const owner = collections.find(item => item.requests.some(request => request.id === target.id));
    const request = owner?.requests.find(item => item.id === target.id);
    if (!owner || !request) return;
    expandWithAncestors(owner.id);
    await startRequestRename(request);
  }
  treeElement.value?.querySelector('.sidebar-rename-input')?.scrollIntoView({block: 'nearest'});
});

function suppressNextClick() {
  const timeout = window.setTimeout(() => document.removeEventListener('click', suppress, true));
  function suppress(event: Event) {
    event.preventDefault();
    event.stopPropagation();
    window.clearTimeout(timeout);
    document.removeEventListener('click', suppress, true);
  }
  document.addEventListener('click', suppress, true);
}

function refreshDropTarget(x: number, y: number, requestId: string) {
  const target = dropFromPoint(x, y, requestId);
  dropTarget.value = target;
  if (target) expandWithAncestors(target.collectionId);
}

function stopRequestDragScroll() {
  if (!dragScrollFrame) return;
  cancelAnimationFrame(dragScrollFrame);
  dragScrollFrame = 0;
}

function tickRequestDragScroll() {
  dragScrollFrame = requestAnimationFrame(tickRequestDragScroll);
  const session = dragSession.value;
  const tree = treeElement.value;
  if (!session?.active || !tree) return;
  const delta = requestDragScrollDelta(dragPointerX, dragPointerY, tree.getBoundingClientRect());
  if (!delta) return;
  const previous = tree.scrollTop;
  tree.scrollTop += delta;
  if (tree.scrollTop !== previous) refreshDropTarget(dragPointerX, dragPointerY, session.requestId);
}

function startRequestDragScroll() {
  if (dragScrollFrame) return;
  dragScrollFrame = requestAnimationFrame(tickRequestDragScroll);
}

function endRequestDrag() {
  stopRequestDragScroll();
  const session = dragSession.value;
  if (session?.source.hasPointerCapture(session.pointerId)) session.source.releasePointerCapture(session.pointerId);
  window.removeEventListener('pointermove', onRequestDragMove);
  window.removeEventListener('pointerup', onRequestDragEnd);
  window.removeEventListener('pointercancel', onRequestDragEnd);
  dragSession.value = undefined;
  dropTarget.value = undefined;
}

function dropFromPoint(x: number, y: number, requestId: string): RequestDropTarget | undefined {
  const element = document.elementFromPoint(x, y);
  const row = element?.closest<HTMLElement>('.request-row');
  if (row?.dataset.requestId && row.dataset.collectionId) {
    if (row.dataset.requestId === requestId) return;
    const bounds = row.getBoundingClientRect();
    return {
      collectionId: row.dataset.collectionId,
      requestId: row.dataset.requestId,
      kind: y < bounds.top + bounds.height / 2 ? RequestDropKind.Before : RequestDropKind.After,
    };
  }
  const heading = element?.closest<HTMLElement>('.collection-heading');
  if (heading?.dataset.collectionId) {
    return {collectionId: heading.dataset.collectionId, kind: RequestDropKind.Into};
  }
}

function onRequestDragMove(event: PointerEvent) {
  const session = dragSession.value;
  if (!session || event.pointerId !== session.pointerId) return;
  const deltaX = event.clientX - session.startX;
  const deltaY = event.clientY - session.startY;
  if (!session.active) {
    if (deltaX * deltaX + deltaY * deltaY < RequestDragThresholdPx * RequestDragThresholdPx) return;
    session.source.setPointerCapture(session.pointerId);
    dragSession.value = {...session, active: true};
    dragPointerX = event.clientX;
    dragPointerY = event.clientY;
    startRequestDragScroll();
  }
  event.preventDefault();
  dragPointerX = event.clientX;
  dragPointerY = event.clientY;
  refreshDropTarget(event.clientX, event.clientY, session.requestId);
}

function onRequestDragEnd(event: PointerEvent) {
  const session = dragSession.value;
  if (!session || event.pointerId !== session.pointerId) return;
  const target = session.active ? dropTarget.value : undefined;
  const requestId = session.requestId;
  const dragged = session.active;
  endRequestDrag();
  if (!dragged || !target) return;
  suppressNextClick();
  const owner = workspace.value.collections.find(item => item.id === target.collectionId);
  if (!owner) return;
  void relocateRequest(requestId, target.collectionId, requestInsertionIndex(owner, target.requestId, target.kind));
}

function startRequestDrag(event: PointerEvent, request: ApiRequest) {
  if (event.button !== RequestDragButton || event.pointerType === 'touch') return;
  endRequestDrag();
  dragSession.value = {
    requestId: request.id,
    pointerId: event.pointerId,
    startX: event.clientX,
    startY: event.clientY,
    active: false,
    source: event.currentTarget as HTMLElement,
  };
  window.addEventListener('pointermove', onRequestDragMove, {passive: false});
  window.addEventListener('pointerup', onRequestDragEnd);
  window.addEventListener('pointercancel', onRequestDragEnd);
}

onBeforeUnmount(endRequestDrag);
</script>
<template>
  <aside class="sidebar">
    <div class="sidebar-heading">
      <h2>{{ t.Collections() }}</h2>
      <div class="icon-actions">
        <IconButton
            icon="search"
            :label="t.Search()"
            :class="{active: sidebarSearchVisible}"
            :aria-pressed="sidebarSearchVisible"
            @click="toggleSearch"
        />
        <IconButton
            icon="folder-plus"
            :label="t.NewCollection()"
            @click="addCollection()"
        />
        <IconButton
            icon="plus"
            :label="t.NewRequest()"
            @click="createRequest()"
        />
      </div>
    </div>
    <div v-if="sidebarSearchVisible" class="search-box">
      <Icon name="search"/>
      <input
          ref="searchInput"
          v-model="search"
          :aria-label="t.Search()"
          :placeholder="t.Search()"
      />
    </div>
    <div ref="treeElement" class="collection-tree" :class="{'request-dragging': Boolean(dragRequestId)}">
      <SidebarCollectionNode v-for="owner in visibleRootCollections" :key="owner.id" :owner="owner"
                             :collections="workspace.collections" :expanded="expanded" :search="search"
                             :active-request-id="active" :selected-collection-id="collectionId"
                             :drag-request-id="dragRequestId"
                             :drop-collection-id="dropTarget?.collectionId ?? ''"
                             :drop-request-id="dropTarget?.requestId ?? ''"
                             :drop-kind="dropTarget?.kind ?? ''"
                             :renaming-request-id="renamingRequestId"
                             :renaming-collection-id="renamingCollectionId"
                             :selected-keys="selectedKeys"
                             @request-rename="startRequestRename"
                             @request-rename-done="finishRequestRename"
                             @collection-rename-done="finishCollectionRename"
                             @toggle="toggleCollection"
                             @select="clickCollection"
                             @open-request="clickRequest"
                             @collection-menu="showCollectionMenu"
                             @request-menu="showRequestMenu"
                             @request-drag-start="startRequestDrag"/>
    </div>
  </aside>
  <CollectionSettings v-if="settingsCollection" :collection="settingsCollection"
                      @close="settingsCollection = undefined"/>
  <SidebarContextMenu v-if="requestMenu" :kind="SidebarMenuKind.Request"
                      :key="requestMenu.request.id + ':' + requestMenu.x + ':' + requestMenu.y"
                      :x="requestMenu.x" :y="requestMenu.y" :trigger="requestMenu.trigger"
                      :label="requestMenu.request.name" :selection-count="requestMenu.count"
                      @close="requestMenu = undefined"
                      @rename="startRequestRename(requestMenu.request)"
                      @copy="duplicateRequest(requestMenu.request, requestMenu.owner)"
                      @delete="deleteRows(requestKey(requestMenu.request.id))"/>
  <SidebarContextMenu v-if="collectionMenu" :kind="SidebarMenuKind.Collection"
                      :key="collectionMenu.owner.id + ':' + collectionMenu.x + ':' + collectionMenu.y"
                      :x="collectionMenu.x" :y="collectionMenu.y" :trigger="collectionMenu.trigger"
                      :label="collectionMenu.owner.name" :selection-count="collectionMenu.count"
                      @close="collectionMenu = undefined"
                      @run="openRunner(collectionMenu.owner)"
                      @add="createRequest(collectionMenu.owner)"
                      @add-collection="addCollection(collectionMenu.owner)"
                      @settings="settingsCollection = collectionMenu.owner"
                      @rename="startCollectionRename(collectionMenu.owner)"
                      @copy="duplicateCollection(collectionMenu.owner)"
                      @delete="deleteRows(collectionKey(collectionMenu.owner.id))"/>
</template>
