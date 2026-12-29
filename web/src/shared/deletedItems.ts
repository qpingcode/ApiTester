import type {ApiRequest, Collection} from './model.js';
import {collectionSubtreeIds} from './collectionTree.js';

/** What one delete removed, with the positions needed to put everything back. */
export type DeletedItems = {
    collections: { index: number; collection: Collection }[];
    requests: { ownerId: string; index: number; request: ApiRequest }[];
};

export type DeletionPlan = {
    /** Every collection that goes, including the descendants of the chosen ones. */
    collectionIds: Set<string>;
    /** Chosen requests that are not already inside a collection that goes. */
    requestIds: Set<string>;
    /** How many rows the user chose, counting a collection once whatever it contains. */
    chosen: number;
    /** How many requests disappear in total. */
    requestTotal: number;
};

const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value));

/** Resolves chosen rows into what actually has to be removed. Unknown ids are ignored. */
export function deletionPlan(collections: Collection[], chosenCollectionIds: string[], chosenRequestIds: string[]): DeletionPlan {
    const collectionIds = new Set<string>();
    for (const id of chosenCollectionIds) {
        if (!collections.some(owner => owner.id === id)) continue;
        for (const member of collectionSubtreeIds(collections, id)) collectionIds.add(member);
    }
    const wanted = new Set(chosenRequestIds);
    const requestIds = new Set(collections
        .filter(owner => !collectionIds.has(owner.id))
        .flatMap(owner => owner.requests.filter(request => wanted.has(request.id)).map(request => request.id)));
    // A chosen collection inside another chosen collection is not a separate row to count.
    const topCollections = collections.filter(owner => collectionIds.has(owner.id) && !(owner.parentId && collectionIds.has(owner.parentId)));
    const requestsInside = collections.filter(owner => collectionIds.has(owner.id)).reduce((total, owner) => total + owner.requests.length, 0);
    return {
        collectionIds,
        requestIds,
        chosen: topCollections.length + requestIds.size,
        requestTotal: requestsInside + requestIds.size,
    };
}

/** Removes the planned items. Remaining collections are changed in place; the removed items are copied. */
export function removeItems(collections: Collection[], plan: DeletionPlan): { remaining: Collection[]; deleted: DeletedItems } {
    const deleted: DeletedItems = {collections: [], requests: []};
    const remaining: Collection[] = [];
    collections.forEach((owner, index) => {
        if (plan.collectionIds.has(owner.id)) {
            deleted.collections.push({index, collection: clone(owner)});
            return;
        }
        owner.requests.forEach((request, position) => {
            if (plan.requestIds.has(request.id)) deleted.requests.push({ownerId: owner.id, index: position, request: clone(request)});
        });
        if (owner.requests.some(request => plan.requestIds.has(request.id))) {
            owner.requests = owner.requests.filter(request => !plan.requestIds.has(request.id));
        }
        remaining.push(owner);
    });
    return {remaining, deleted};
}

/**
 * Puts removed items back where they were. Anything whose place is gone still comes back:
 * a collection without its parent becomes a root collection, and a request without its
 * collection goes to the first collection.
 */
export function restoreItems(collections: Collection[], deleted: DeletedItems): {
    collections: Collection[]; collectionIds: string[]; requestIds: string[];
} {
    const result = [...collections];
    const collectionIds: string[] = [];
    const requestIds: string[] = [];
    const incoming = new Set(deleted.collections.map(item => item.collection.id));
    for (const {index, collection} of [...deleted.collections].sort((a, b) => a.index - b.index)) {
        if (result.some(owner => owner.id === collection.id)) continue;
        const restored = clone(collection);
        const parentKnown = result.some(owner => owner.id === restored.parentId) || incoming.has(restored.parentId ?? '');
        if (restored.parentId && !parentKnown) delete restored.parentId;
        result.splice(Math.min(index, result.length), 0, restored);
        collectionIds.push(restored.id);
    }
    for (const {ownerId, index, request} of [...deleted.requests].sort((a, b) => a.index - b.index)) {
        if (result.some(owner => owner.requests.some(item => item.id === request.id))) continue;
        const owner = result.find(item => item.id === ownerId) ?? result[0];
        if (!owner) continue;
        const position = owner.id === ownerId ? Math.min(index, owner.requests.length) : owner.requests.length;
        owner.requests.splice(position, 0, clone(request));
        requestIds.push(request.id);
    }
    return {collections: result, collectionIds, requestIds};
}
