import {
    DialogKind,
    Choice,
    RequestPanelId,
    ResponseBodyFormat,
    ResponsePanelId,
    type Tab,
} from './workspaceTypes.js';
import {useDialogs} from './useDialogs.js';
import {useRuns} from '../runs/useRuns.js';
import {createWorkspaceMutator} from './workspacePersistence.js';
import {
    parseWorkspaceViewState,
    DefaultSidebarWidth,
    DefaultRequestPercent,
    WorkspaceViewStateVersion,
    type WorkspaceViewState,
} from './workspaceViewState.js';

import {computed, ref, watch} from 'vue';
import {HostEvents} from '@qping/plugin-bus/web';
import {bus} from '../../localization/i18n.js';
import {useText} from '../../localization/locale.js';
import {rpc, notification, errorText} from '../../services/rpc.js';
import {
    Routes,
    HttpMethod,
    Limits,
    BodyKind,
    AuthKind,
    KeyLocation,
    ExecutionState,
    TestState,
    ErrorKind,
    emptyWorkspace,
    newRequest,
    parseQuery,
    queryUrl,
    type Workspace,
    type ApiRequest,
    type Collection,
    type Environment,
    type Settings,
    type CookieRecord,
} from '../../../shared/model.js';
import {collectionSubtreeIds, newCollection, rootCollections} from '../../../shared/collectionTree.js';
import {deletionPlan, removeItems, restoreItems, type DeletedItems} from '../../../shared/deletedItems.js';

/** How many deletes Ctrl+Z can take back; older ones are forgotten. */
const MaximumUndoneDeletes = 10;
import {placeRequest, requestRelocation} from '../../../shared/requestPlacement.js';
import {placeListItem} from '../../../shared/listReorder.js';

const RunnerTabId = 'api-tester:runner';

export function useWorkspace() {
    const uid = () => crypto.randomUUID();
    const HttpMethods = Object.values(HttpMethod);
    const t = useText();
    const workspace = ref<Workspace>(emptyWorkspace());
    const workspaceReady = ref(false);
    const loadingWorkspace = ref(false);
    const workspaceLoadFailed = ref(false);
    const tabs = ref<Tab[]>([]);
    const documentTabIds = ref<string[]>([]);
    const active = ref('');
    const expandedCollectionIds = ref(new Set<string>());
    const requestPanels = ref<Record<string, RequestPanelId>>({});
    const responsePanels = ref<Record<string, ResponsePanelId>>({});
    const responseBodyFormats = ref<Record<string, ResponseBodyFormat>>({});
    const responseBodyPreviews = ref<Record<string, boolean>>({});
    const responseBodyFormatting = ref<Record<string, boolean>>({});
    const runnerOpen = ref(false);
    const runnerActive = ref(false);
    const revealRequestId = ref('');
    /** Rows the sidebar should select and show, set after a delete is undone. */
    const sidebarSelect = ref<{collectionIds: string[]; requestIds: string[]}>();
    /** The most recent deletes, newest last. Kept for this session only. */
    const deletedStack: DeletedItems[] = [];
    /** A row the sidebar should put into inline rename, set right after the row is created. */
    const sidebarRename = ref<{kind: 'collection' | 'request'; id: string}>();
    const collectionId = ref('');
    const search = ref('');
    const sidebarSearchVisible = ref(false);
    const sidebarWidth = ref(DefaultSidebarWidth);
    const requestPercent = ref(DefaultRequestPercent);
    const tab = computed(() =>
        tabs.value.find((item) => item.request.id === active.value),
    );
    const collection = computed(() =>
        workspace.value.collections.find((item) => item.id === collectionId.value),
    );
    const environment = computed(() =>
        workspace.value.environments.find(
            (item) => item.id === workspace.value.environmentId,
        ),
    );
    const cookies = ref<CookieRecord[]>([]);
    const {
        modal,
        choose,
        name,
        confirm,
        confirmCloseWithoutSaving,
        finishModal,
    } = useDialogs();
    const {
        batch,
        batchId,
        selectedRunResultIndex,
        runnerStage,
        runnerCollection,
        runnerRequests,
        iterations,
        delayMs,
        dataFileName,
        iterationData,
        dataFileError,
        persistResponses,
        stopOnError,
        startingBatch,
        runInput,
        monitor,
        send,
        configureRun,
        loadDataFile,
        runBatch,
        cancelBatch,
        executionCounts,
        testCounts,
        testResultCounts,
        RunnerStage,
    } = useRuns(workspace, tabs, collection, environment);
    const notificationText = computed(() => {
        t.value;
        return typeof notification.value === 'string'
            ? notification.value
            : errorText(notification.value);
    });
    const authOptions = computed(() => [
        [AuthKind.Inherit, t.value.InheritAuth()],
        [AuthKind.None, t.value.None()],
        [AuthKind.Basic, t.value.Basic()],
        [AuthKind.Bearer, t.value.Bearer()],
        [AuthKind.ApiKey, t.value.ApiKey()],
        [AuthKind.Windows, t.value.WindowsAuth()],
    ]);
    const bodyOptions = computed(() => [
        [BodyKind.None, t.value.None()],
        [BodyKind.Json, t.value.Json()],
        [BodyKind.Text, t.value.Text()],
        [BodyKind.Form, t.value.Form()],
        [BodyKind.Multipart, t.value.Multipart()],
        [BodyKind.Binary, t.value.Binary()],
    ]);
    const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value));
    const dirty = (item: Tab) => JSON.stringify(item.request) !== item.baseline;

    function execution(state: ExecutionState): string {
        return {
            [ExecutionState.Complete]: t.value.Complete,
            [ExecutionState.Failed]: t.value.Failed,
            [ExecutionState.Cancelled]: t.value.Cancelled,
            [ExecutionState.Skipped]: t.value.Skipped,
        }[state]();
    }

    function test(state: TestState): string {
        return {
            [TestState.Passed]: t.value.Passed,
            [TestState.Failed]: t.value.TestFailed,
            [TestState.Untested]: t.value.Untested,
            [TestState.NotApplicable]: t.value.NotApplicable,
        }[state]();
    }

    const mutate = createWorkspaceMutator(workspace, value => rpc(Routes.save, value));

    function restoreViewState(value: Workspace, source: unknown) {
        const saved = parseWorkspaceViewState(source);
        const requests = new Map<string, {request: ApiRequest; collectionId: string; detached: boolean}>(
            value.collections.flatMap(owner =>
            owner.requests.map(request => [request.id, {request, collectionId: owner.id, detached: false}] as const),
            ),
        );
        for (const request of saved.detachedRequests) if (!requests.has(request.id)) {
            requests.set(request.id, {request, collectionId: '', detached: true});
        }
        const collectionIds = new Set(value.collections.map(owner => owner.id));
        tabs.value = saved.openRequestIds.flatMap(id => {
            const item = requests.get(id);
            return item ? [{
                request: clone(item.request),
                collectionId: item.collectionId,
                baseline: item.detached ? '' : JSON.stringify(item.request),
                runId: '',
                running: false,
            }] : [];
        });
        documentTabIds.value = tabs.value.map(item => item.request.id);
        active.value = documentTabIds.value.includes(saved.activeRequestId)
            ? saved.activeRequestId
            : documentTabIds.value.at(-1) || '';
        expandedCollectionIds.value = new Set(
            saved.expandedCollectionIds.filter(id => collectionIds.has(id)),
        );
        requestPanels.value = saved.requestPanels;
        responsePanels.value = saved.responsePanels;
        responseBodyFormats.value = saved.responseBodyFormats;
        responseBodyPreviews.value = saved.responseBodyPreviews;
        responseBodyFormatting.value = saved.responseBodyFormatting;
        sidebarSearchVisible.value = saved.sidebarSearchVisible;
        sidebarWidth.value = saved.sidebarWidth;
        requestPercent.value = saved.requestPercent;
    }

    let pendingViewStateSave = Promise.resolve();

    function persistViewState(state: WorkspaceViewState): Promise<void> {
        const operation = pendingViewStateSave.catch(() => {
        }).then(async () => {
            await rpc(Routes.saveViewState, state);
        });
        pendingViewStateSave = operation;
        return operation;
    }

    watch(
        [documentTabIds, active, expandedCollectionIds, requestPanels, responsePanels, responseBodyFormats, responseBodyPreviews, responseBodyFormatting, sidebarSearchVisible, sidebarWidth, requestPercent],
        () => {
            if (!workspaceReady.value) return;
            const requestIds = new Set(workspace.value.collections.flatMap(owner =>
                owner.requests.map(request => request.id),
            ));
            const collectionIds = new Set(workspace.value.collections.map(owner => owner.id));
            const openTabIds = new Set(tabs.value.map(item => item.request.id));
            const filterRecord = <T>(values: Record<string, T>) =>
                Object.fromEntries(Object.entries(values).filter(([id]) =>
                    requestIds.has(id) || openTabIds.has(id),
                ));
            void persistViewState({
                version: WorkspaceViewStateVersion,
                openRequestIds: documentTabIds.value.filter(id => openTabIds.has(id)),
                detachedRequests: tabs.value
                    .filter(item => !requestIds.has(item.request.id))
                    .map(item => clone(item.request)),
                activeRequestId: active.value,
                expandedCollectionIds: [...expandedCollectionIds.value].filter(id => collectionIds.has(id)),
                requestPanels: filterRecord(requestPanels.value),
                responsePanels: filterRecord(responsePanels.value),
                responseBodyFormats: filterRecord(responseBodyFormats.value),
                responseBodyPreviews: filterRecord(responseBodyPreviews.value),
                responseBodyFormatting: filterRecord(responseBodyFormatting.value),
                sidebarSearchVisible: sidebarSearchVisible.value,
                sidebarWidth: sidebarWidth.value,
                requestPercent: requestPercent.value,
            }).catch(error => console.error('Could not persist API Tester view state.', error));
        },
        {deep: true, flush: 'sync'},
    );

    async function insertCollection(parent?: Collection): Promise<Collection> {
        const created = newCollection(uid(), t.value.NewCollection(), parent?.id);
        await mutate(() => workspace.value.collections.push(created));
        // Read it back: the stored collection is the reactive one that later edits must change.
        return workspace.value.collections.find(candidate => candidate.id === created.id)!;
    }

    /** Adds a collection under a default name and lets the user type the real one in the tree. */
    async function addCollection(parent?: Collection) {
        const created = await insertCollection(parent);
        collectionId.value = created.id;
        sidebarRename.value = {kind: 'collection', id: created.id};
    }

    async function renameCollection(owner: Collection, value: string) {
        const name = value.trim();
        if (!name || name === owner.name) return;
        await mutate(() => (owner.name = name));
    }

    async function duplicateCollection(owner: Collection) {
        const value = await name(owner.name);
        if (!value) return;
        const subtreeIds = collectionSubtreeIds(workspace.value.collections, owner.id);
        const originals = workspace.value.collections.filter(candidate => subtreeIds.has(candidate.id));
        const copiedIds = new Map(originals.map(candidate => [candidate.id, uid()]));
        const copies = originals.map(candidate => ({
            ...clone(candidate),
            id: copiedIds.get(candidate.id)!,
            name: candidate.id === owner.id ? value : candidate.name,
            parentId: candidate.id === owner.id ? owner.parentId : copiedIds.get(candidate.parentId!),
            requests: candidate.requests.map(request => ({...clone(request), id: uid()})),
        }));
        await mutate(() => workspace.value.collections.push(...copies));
        collectionId.value = copiedIds.get(owner.id)!;
    }

    /**
     * Deletes collections (with everything inside them) and requests in one step, after one
     * confirmation. The step can be taken back with `undoDelete`.
     */
    async function deleteItems(chosenCollectionIds: string[], chosenRequestIds: string[]) {
        const collections = workspace.value.collections;
        const plan = deletionPlan(collections, chosenCollectionIds, chosenRequestIds);
        if (!plan.chosen) return;
        const onlyRequestId = plan.collectionIds.size ? undefined : plan.requestIds.size === 1 ? [...plan.requestIds][0] : undefined;
        const onlyRequest = onlyRequestId
            ? tabs.value.find(item => item.request.id === onlyRequestId)?.request
                ?? collections.flatMap(owner => owner.requests).find(request => request.id === onlyRequestId)
            : undefined;
        const message = onlyRequest
            ? () => t.value.DeleteItem({name: onlyRequest.name})
            : plan.chosen === 1
                ? () => t.value.DeleteCollection({count: plan.requestTotal})
                : () => t.value.DeleteSelection({count: plan.chosen, requests: plan.requestTotal});
        if (!(await confirm(message))) return;
        for (const item of [...tabs.value].filter(
            item => plan.collectionIds.has(item.collectionId) || plan.requestIds.has(item.request.id),
        ))
            if (!(await closeTab(item))) return;
        const selectedParentId = collections.find(owner => owner.id === collectionId.value)?.parentId;
        let deleted: DeletedItems | undefined;
        await mutate(() => {
            const removal = removeItems(workspace.value.collections, plan);
            workspace.value.collections = removal.remaining;
            deleted = removal.deleted;
        });
        if (deleted) {
            deletedStack.push(deleted);
            if (deletedStack.length > MaximumUndoneDeletes) deletedStack.shift();
        }
        if (plan.collectionIds.has(collectionId.value)) {
            collectionId.value = workspace.value.collections.some(item => item.id === selectedParentId)
                ? selectedParentId!
                : '';
        }
    }

    /** Puts back what the most recent delete removed. False when there is nothing to take back. */
    async function undoDelete(): Promise<boolean> {
        const deleted = deletedStack.pop();
        if (!deleted) return false;
        let restored: {collectionIds: string[]; requestIds: string[]} | undefined;
        try {
            await mutate(() => {
                const result = restoreItems(workspace.value.collections, deleted);
                workspace.value.collections = result.collections;
                restored = {collectionIds: result.collectionIds, requestIds: result.requestIds};
            });
        } catch (error) {
            deletedStack.push(deleted);
            throw error;
        }
        sidebarSelect.value = restored;
        return true;
    }

    async function deleteCollection(owner: Collection) {
        await deleteItems([owner.id], []);
    }

    function ownerCollection(id: string | undefined) {
        return id
            ? workspace.value.collections.find(item => item.id === id)
            : undefined;
    }

    function open(request: ApiRequest, owner = '') {
        if (!tabs.value.some((item) => item.request.id === request.id)) {
            tabs.value.push({
                request: clone(request),
                collectionId: owner,
                baseline: owner ? JSON.stringify(request) : '',
                runId: '',
                running: false,
            });
            documentTabIds.value.push(request.id);
        }
        activateRequest(request.id);
    }

    async function createRequest(owner?: Collection) {
        let target: Collection | undefined = owner
            ?? collection.value
            ?? ownerCollection(tab.value?.collectionId)
            ?? rootCollections(workspace.value.collections)[0];
        target ??= await insertCollection();
        const request = newRequest(uid(), t.value.NewRequest());
        await mutate(() => target.requests.push(request));
        open(request, target.id);
        sidebarRename.value = {kind: 'request', id: request.id};
    }

    async function duplicateRequest(request: ApiRequest, owner: Collection) {
        const draft = tabs.value.find(item => item.request.id === request.id)?.request || request;
        const copy = {...clone(draft), id: uid()};
        await mutate(() => owner.requests.splice(
            owner.requests.findIndex(item => item.id === request.id) + 1, 0, copy,
        ));
        open(copy, owner.id);
        revealRequestId.value = copy.id;
    }

    /** Renames a saved request and keeps an open tab's name in step without marking it unsaved. */
    async function renameRequest(request: ApiRequest, value: string) {
        const name = value.trim();
        if (!name || name === request.name) return;
        await mutate(() => (request.name = name));
        const item = tabs.value.find(tab => tab.request.id === request.id);
        if (!item) return;
        if (item.baseline) item.baseline = JSON.stringify({...JSON.parse(item.baseline), name});
        item.request.name = name;
    }

    function activateRequest(id: string) {
        active.value = id;
        runnerActive.value = false;
        collectionId.value = '';
    }

    function showRunner() {
        if (!batch.value) return;
        if (!runnerOpen.value) documentTabIds.value.push(RunnerTabId);
        runnerOpen.value = true;
        runnerActive.value = true;
        runnerStage.value = RunnerStage.Results;
    }

    /** Returns to the open runner tab, keeping its stage (configuration or results). */
    function activateRunner() {
        if (runnerOpen.value) runnerActive.value = true;
    }

    function closeRunner() {
        runnerOpen.value = false;
        runnerActive.value = false;
        documentTabIds.value = documentTabIds.value.filter(
            id => id !== RunnerTabId,
        );
    }

    function openRunner(owner: Collection | undefined = collection.value) {
        if (batch.value && !batch.value.done) {
            showRunner();
            return;
        }
        if (!owner || !configureRun(owner)) return;
        if (!runnerOpen.value) documentTabIds.value.push(RunnerTabId);
        runnerOpen.value = true;
        runnerActive.value = true;
    }

    async function closeOtherTabs(item: Tab) {
        for (const other of [...tabs.value]) if (other !== item && !(await closeTab(other))) return;
        activateRequest(item.request.id);
    }

    async function closeAllTabs() {
        for (const item of [...tabs.value]) if (!(await closeTab(item))) return;
    }

    function revealInSidebar(item: Tab) {
        revealRequestId.value = item.request.id;
    }

    async function saveTab(item: Tab): Promise<boolean> {
        let owner = workspace.value.collections.find(
            (owner) => owner.id === item.collectionId,
        );
        if (!owner) {
            if (!workspace.value.collections.length) await addCollection();
            if (!workspace.value.collections.length) return false;
            const id = await choose<string | null>(
                DialogKind.Collection,
                t.value.SaveTarget,
                collectionId.value || workspace.value.collections[0].id,
            );
            if (!id) return false;
            owner = workspace.value.collections.find((owner) => owner.id === id);
        }
        if (!owner) return false;
        const target = owner;
        const saved = clone(item.request);
        await mutate(() => {
            const index = target.requests.findIndex(
                (request) => request.id === item.request.id,
            );
            if (index < 0) target.requests.push(saved);
            else target.requests[index] = saved;
        });
        item.collectionId = target.id;
        item.baseline = JSON.stringify(saved);
        return true;
    }

    async function closeTab(item: Tab): Promise<boolean> {
        if (dirty(item)) {
            const choice = await choose<Choice>(DialogKind.Unsaved, () =>
                t.value.Unsaved({name: item.request.name}),
            );
            if (
                choice === Choice.Cancel ||
                (choice === Choice.Save && !(await saveTab(item)))
            )
                return false;
        }
        if (item.runId) await rpc(Routes.release, {id: item.runId});
        tabs.value = tabs.value.filter((tab) => tab.request.id !== item.request.id);
        documentTabIds.value = documentTabIds.value.filter(
            id => id !== item.request.id,
        );
        if (active.value === item.request.id)
            active.value = tabs.value.at(-1)?.request.id || '';
        return true;
    }

    async function deleteRequest(item: Tab) {
        await deleteItems([], [item.request.id]);
    }

    function reorderDocumentTab(tabId: string, targetIndex: number) {
        const ids = documentTabIds.value.slice();
        if (!placeListItem(ids, tabId, targetIndex)) return;
        documentTabIds.value = ids;
    }

    async function relocateRequest(requestId: string, targetCollectionId: string, targetIndex: number) {
        if (!requestRelocation(workspace.value.collections, requestId, targetCollectionId, targetIndex)) return;
        await mutate(() => {
            placeRequest(workspace.value.collections, requestId, targetCollectionId, targetIndex);
        });
        const item = tabs.value.find(tab => tab.request.id === requestId);
        if (item) item.collectionId = targetCollectionId;
    }

    async function addEnvironment() {
        const draft: Environment = {id: uid(), name: '', variables: []};
        if (await choose(DialogKind.Environment, t.value.NewEnvironment, '', {environment: draft})) {
            draft.name = draft.name.trim();
            await mutate(() => workspace.value.environments.push(draft));
        }
    }

    async function refreshCookies() {
        cookies.value = await rpc<CookieRecord[]>(Routes.listCookies);
    }

    async function clearCookies() {
        await rpc(Routes.cookies);
        await refreshCookies();
    }

    async function sendRequest(item: Tab) {
        try {
            await send(item);
        } finally {
            await refreshCookies();
        }
    }

    async function switchEnvironment(id: string) {
        await rpc(Routes.environment, {id});
        await mutate(() => (workspace.value.environmentId = id));
        await refreshCookies();
    }

    async function editEnvironment() {
        if (!environment.value) return;
        const copy = clone(environment.value);
        if (
            await choose(DialogKind.Environment, t.value.EditEnvironment, '', {
                environment: copy,
            })
        ) {
            copy.name = copy.name.trim();
            await mutate(
                () =>
                    (workspace.value.environments[
                        workspace.value.environments.findIndex(
                            (item) => item.id === copy.id,
                        )
                        ] = copy),
            );
        }
    }

    async function duplicateEnvironment() {
        const owner = environment.value;
        if (!owner) return;
        const value = await name(owner.name);
        if (value)
            await mutate(() =>
                workspace.value.environments.push({
                    ...clone(owner),
                    id: crypto.randomUUID(),
                    name: value,
                }),
            );
    }

    async function deleteEnvironment() {
        const owner = environment.value;
        if (
            !owner ||
            !(await confirm(() => t.value.DeleteItem({name: owner.name})))
        )
            return;
        await rpc(Routes.environment, {id: ''});
        await mutate(() => {
            workspace.value.environments = workspace.value.environments.filter(
                (item) => item.id !== owner.id,
            );
            workspace.value.environmentId = '';
        });
        await refreshCookies();
    }

    async function defaults() {
        const copy = clone(workspace.value.defaults);
        if (
            await choose(DialogKind.Defaults, t.value.Defaults, '', {
                settings: copy,
            })
        )
            await mutate(() => (workspace.value.defaults = copy));
    }

    async function changeUrl(event: Event, item: Tab): Promise<boolean> {
        const value = (event.target as HTMLInputElement).value;
        if (
            item.request.params.some((pair) => !pair.enabled) &&
            !(await confirm(() => t.value.ReplaceParams()))
        ) {
            (event.target as HTMLInputElement).value = item.request.url;
            return false;
        }
        try {
            const parsed = parseQuery(value.trim());
            item.request.url = value;
            item.request.params = parsed;
            return true;
        } catch {
            notification.value = {kind: ErrorKind.Configuration, field: 'url'};
            (event.target as HTMLInputElement).value = item.request.url;
            return false;
        }
    }

    function changeParams(item: Tab) {
        item.request.url = queryUrl(item.request.url, item.request.params);
    }

    function formatBody(item: Tab) {
        try {
            item.request.body.text = JSON.stringify(
                JSON.parse(item.request.body.text),
                null,
                2,
            );
        } catch {
            notification.value = t.value.BadJson();
        }
    }

    async function pickBinary(item: Tab) {
        const file = await rpc<{
            path: string;
            size: number;
            contentType: string;
        } | null>(Routes.file);
        if (file) {
            item.request.body.file = file.path;
            item.request.body.contentType = file.contentType;
            item.request.body.fileSize = file.size;
        }
    }

    /** The settings a request runs with when it does not override them: its collection's, else the defaults. */
    function inheritedSettings(item: Tab): Settings {
        const owner = workspace.value.collections.find(collection => collection.id === item.collectionId);
        return owner?.settings || workspace.value.defaults;
    }

    function override(item: Tab, event: Event) {
        item.request.settings = (event.target as HTMLInputElement).checked
            ? clone(inheritedSettings(item))
            : undefined;
    }

    function filtered(owner: Collection) {
        return owner.requests.filter((request) =>
            (request.name + ' ' + request.url)
                .toLowerCase()
                .includes(search.value.toLowerCase()),
        );
    }

    function selectCollection(id: string) {
        collectionId.value = id;
    }

    let closing = false;

    async function releaseBestEffort(id: string): Promise<void> {
        try {
            await bus.call(Routes.release, {id});
        } catch (error) {
            console.warn('Could not release API Tester run during close.', error);
        }
    }

    async function beforeClose(): Promise<boolean> {
        if (closing) return false;
        closing = true;
        try {
            for (const item of tabs.value) {
                if (!dirty(item)) continue;
                const choice = await choose<Choice>(DialogKind.Unsaved, () =>
                    t.value.Unsaved({name: item.request.name}),
                );
                if (choice === Choice.Cancel) return false;
                if (choice === Choice.Save) {
                    try {
                        if (!(await saveTab(item))) return false;
                    } catch (error) {
                        console.error(error);
                        if (!(await confirmCloseWithoutSaving())) return false;
                        break;
                    }
                }
            }
            for (const item of tabs.value) {
                item.baseline = JSON.stringify(item.request);
                if (item.runId) await releaseBestEffort(item.runId);
            }
            if (batchId.value) {
                const id = batchId.value;
                batchId.value = '';
                await releaseBestEffort(id);
            }
            await pendingViewStateSave.catch(error =>
                console.error('Could not finish persisting API Tester view state.', error),
            );
            return true;
        } finally {
            closing = false;
        }
    }

    (
        window as unknown as { mytoolsBeforeClose: () => Promise<boolean> }
    ).mytoolsBeforeClose = beforeClose;
    window.addEventListener('beforeunload', (event) => {
        if (tabs.value.some(dirty)) {
            event.preventDefault();
            event.returnValue = '';
        }
    });
    document.addEventListener('keydown', (event) => {
        if (event.ctrlKey && event.key.toLowerCase() === 's') {
            event.preventDefault();
            if (tab.value) void saveTab(tab.value).catch(console.error);
        }
    });

    async function loadWorkspace() {
        if (workspaceReady.value || loadingWorkspace.value) return;
        loadingWorkspace.value = true;
        workspaceLoadFailed.value = false;
        try {
            const [value, savedViewState] = await Promise.all([
                rpc<Workspace>(Routes.load),
                rpc<unknown>(Routes.loadViewState).catch(error => {
                    console.warn('Could not load API Tester view state.', error);
                    return null;
                }),
            ]);
            workspace.value = value;
            restoreViewState(value, savedViewState);
            workspaceReady.value = true;
            notification.value = '';
        } catch (error) {
            workspaceLoadFailed.value = true;
            console.error(error);
        } finally {
            loadingWorkspace.value = false;
        }
        if (workspaceReady.value) await refreshCookies().catch(console.error);
    }

    bus.on(HostEvents.Initialize, () => {
        void loadWorkspace();
    });
    bus.on(HostEvents.LanguageChanged, () => {
        if (typeof notification.value === 'string') notification.value = '';
    });

    return {
        HttpMethods,
        t,
        workspace,
        workspaceReady,
        loadingWorkspace,
        workspaceLoadFailed,
        loadWorkspace,
        tabs,
        documentTabIds,
        RunnerTabId,
        active,
        expandedCollectionIds,
        requestPanels,
        responsePanels,
        responseBodyFormats,
        responseBodyPreviews,
        responseBodyFormatting,
        runnerOpen,
        runnerActive,
        revealRequestId,
        sidebarRename,
        sidebarSelect,
        deleteItems,
        undoDelete,
        collectionId,
        search,
        sidebarSearchVisible,
        sidebarWidth,
        requestPercent,
        tab,
        collection,
        environment,
        cookies,
        refreshCookies,
        clearCookies,
        modal,
        batch,
        batchId,
        selectedRunResultIndex,
        runnerStage,
        runnerCollection,
        runnerRequests,
        iterations,
        delayMs,
        dataFileName,
        iterationData,
        dataFileError,
        persistResponses,
        stopOnError,
        startingBatch,
        notificationText,
        authOptions,
        bodyOptions,
        dirty,
        executionCounts,
        testCounts,
        testResultCounts,
        execution,
        test,
        name,
        confirm,
        mutate,
        finishModal,
        addCollection,
        createRequest,
        renameCollection,
        duplicateCollection,
        deleteCollection,
        open,
        duplicateRequest,
        renameRequest,
        activateRequest,
        showRunner,
        activateRunner,
        closeRunner,
        saveTab,
        closeTab,
        closeOtherTabs,
        closeAllTabs,
        revealInSidebar,
        deleteRequest,
        reorderDocumentTab,
        relocateRequest,
        addEnvironment,
        switchEnvironment,
        editEnvironment,
        duplicateEnvironment,
        deleteEnvironment,
        defaults,
        changeUrl,
        changeParams,
        formatBody,
        pickBinary,
        override,
        inheritedSettings,
        runInput,
        monitor,
        send: sendRequest,
        openRunner,
        loadDataFile,
        runBatch,
        cancelBatch,
        filtered,
        selectCollection,
        beforeClose,
        uid,
        clone,
        DialogKind,
        Choice,
        RequestPanelId,
        ResponsePanelId,
        ResponseBodyFormat,
        Routes,
        HttpMethod,
        BodyKind,
        AuthKind,
        KeyLocation,
        ExecutionState,
        TestState,
        RunnerStage,
    };
}
