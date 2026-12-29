<script setup lang="ts">
import {computed} from 'vue';
import type {ApiRequest, Collection} from '../../../shared/model.js';
import {HttpMethod} from '../../../shared/model.js';
import {childCollections, collectionMatchesSearch, collectionSubtreeRequests} from '../../../shared/collectionTree.js';
import {RequestDropKind} from '../../../shared/requestPlacement.js';
import {useText} from '../../localization/locale.js';
import Icon from '../../components/common/Icon.vue';
import {collectionKey, requestKey} from './sidebarSelection.js';

defineOptions({name: 'SidebarCollectionNode'});

const props = defineProps<{
  owner: Collection;
  collections: Collection[];
  expanded: Set<string>;
  search: string;
  activeRequestId: string;
  selectedCollectionId: string;
  dragRequestId: string;
  dropCollectionId: string;
  dropRequestId: string;
  dropKind: RequestDropKind | '';
  renamingRequestId: string;
  renamingCollectionId: string;
  /** Rows chosen with Ctrl or Shift click, by selection key. */
  selectedKeys: Set<string>;
}>();
const emit = defineEmits<{
  toggle: [id: string];
  select: [id: string, event: MouseEvent];
  openRequest: [request: ApiRequest, owner: Collection, event: MouseEvent];
  collectionMenu: [event: MouseEvent | KeyboardEvent, owner: Collection];
  requestMenu: [event: MouseEvent | KeyboardEvent, request: ApiRequest, owner: Collection];
  requestDragStart: [event: PointerEvent, request: ApiRequest, owner: Collection];
  requestRename: [request: ApiRequest];
  requestRenameDone: [request: ApiRequest, value: string | null];
  collectionRenameDone: [owner: Collection, value: string | null];
}>();

function inputValue(event: Event): string {
  return (event.target as HTMLInputElement).value;
}

const t = useText();
const children = computed(() => childCollections(props.collections, props.owner.id)
    .filter(child => collectionMatchesSearch(props.collections, child, props.search)));
const requests = computed(() => props.owner.requests.filter(request =>
    (request.name + ' ' + request.url).toLowerCase().includes(props.search.toLowerCase()),
));
const requestCount = computed(() => collectionSubtreeRequests(props.collections, props.owner).length);
const open = computed(() => props.expanded.has(props.owner.id) || Boolean(props.search));
const SidebarMethodAbbreviations: Readonly<Record<string, string | undefined>> = {
  [HttpMethod.Delete]: 'DEL',
  [HttpMethod.Options]: 'OPT',
};

function requestRowClass(request: ApiRequest) {
  return {
    selected: props.activeRequestId === request.id,
    'multi-selected': props.selectedKeys.has(requestKey(request.id)),
    dragging: props.dragRequestId === request.id,
    'drop-before': props.dropRequestId === request.id && props.dropKind === RequestDropKind.Before,
    'drop-after': props.dropRequestId === request.id && props.dropKind === RequestDropKind.After,
  };
}
</script>

<template>
  <div class="collection">
    <div class="collection-heading" :data-collection-id="owner.id"
         :class="{selected: owner.id === selectedCollectionId, 'multi-selected': selectedKeys.has(collectionKey(owner.id)), 'drop-into': dropCollectionId === owner.id && dropKind === RequestDropKind.Into}"
         @contextmenu="emit('collectionMenu', $event, owner)"
         @keydown="emit('collectionMenu', $event, owner)">
      <button class="collection-toggle" type="button" :aria-expanded="open"
              :aria-label="open ? t.CollapseCollection() : t.ExpandCollection()"
              @click="emit('toggle', owner.id)">
        <Icon :name="open ? 'chevron-down' : 'chevron-right'"/>
      </button>
      <div v-if="renamingCollectionId === owner.id" class="collection-title sidebar-rename">
        <Icon name="folder"/>
        <input class="sidebar-rename-input" :value="owner.name" :aria-label="t.Rename()"
               @pointerdown.stop @keydown.stop
               @keydown.enter.prevent="emit('collectionRenameDone', owner, inputValue($event))"
               @keydown.esc.prevent="emit('collectionRenameDone', owner, null)"
               @blur="emit('collectionRenameDone', owner, inputValue($event))"/>
      </div>
      <button v-else class="collection-title" type="button" @click="emit('select', owner.id, $event)">
        <Icon name="folder"/>
        <span>{{ owner.name }}</span><span class="muted">{{ requestCount }}</span>
      </button>
    </div>
    <div v-if="open" class="request-branches">
      <SidebarCollectionNode v-for="child in children" :key="child.id" :owner="child"
                             :collections="collections" :expanded="expanded" :search="search"
                             :active-request-id="activeRequestId"
                             :selected-collection-id="selectedCollectionId"
                             :drag-request-id="dragRequestId"
                             :drop-collection-id="dropCollectionId"
                             :drop-request-id="dropRequestId"
                             :drop-kind="dropKind"
                             :renaming-request-id="renamingRequestId"
                             :renaming-collection-id="renamingCollectionId"
                             :selected-keys="selectedKeys"
                             @request-rename="emit('requestRename', $event)"
                             @request-rename-done="(request, value) => emit('requestRenameDone', request, value)"
                             @collection-rename-done="(owner, value) => emit('collectionRenameDone', owner, value)"
                             @toggle="emit('toggle', $event)"
                             @select="(id, event) => emit('select', id, event)"
                             @open-request="(request, owner, event) => emit('openRequest', request, owner, event)"
                             @collection-menu="(event, owner) => emit('collectionMenu', event, owner)"
                             @request-menu="(event, request, owner) => emit('requestMenu', event, request, owner)"
                             @request-drag-start="(event, request, owner) => emit('requestDragStart', event, request, owner)"/>
      <div v-for="request in requests" :key="request.id" class="request-row"
           :class="requestRowClass(request)"
           :data-request-id="request.id" :data-collection-id="owner.id"
           :title="t.DragRequest()"
           @pointerdown="emit('requestDragStart', $event, request, owner)"
           @contextmenu="emit('requestMenu', $event, request, owner)"
           @keydown="emit('requestMenu', $event, request, owner)">
        <div v-if="renamingRequestId === request.id" class="request-title sidebar-rename">
          <span class="method-label" :data-method="request.method">{{ SidebarMethodAbbreviations[request.method] ?? request.method }}</span>
          <input class="sidebar-rename-input" :value="request.name" :aria-label="t.Rename()"
                 @pointerdown.stop @keydown.stop
                 @keydown.enter.prevent="emit('requestRenameDone', request, inputValue($event))"
                 @keydown.esc.prevent="emit('requestRenameDone', request, null)"
                 @blur="emit('requestRenameDone', request, inputValue($event))"/>
        </div>
        <button v-else class="request-title" :data-request-id="request.id" @click="emit('openRequest', request, owner, $event)"
                @dblclick="emit('requestRename', request)">
          <span class="method-label" :data-method="request.method" :title="request.method"
                :aria-label="request.method">{{ SidebarMethodAbbreviations[request.method] ?? request.method }}</span>
          <span>{{ request.name }}</span>
        </button>
      </div>
    </div>
  </div>
</template>
