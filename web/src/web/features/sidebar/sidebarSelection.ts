/** Keys for the rows of the collection tree, so collections and requests share one selection. */
const CollectionPrefix = 'c:';
const RequestPrefix = 'r:';

export const collectionKey = (id: string) => CollectionPrefix + id;
export const requestKey = (id: string) => RequestPrefix + id;

/** Splits selection keys back into collection ids and request ids. */
export function splitKeys(keys: Iterable<string>): { collectionIds: string[]; requestIds: string[] } {
    const collectionIds: string[] = [];
    const requestIds: string[] = [];
    for (const key of keys) {
        if (key.startsWith(CollectionPrefix)) collectionIds.push(key.slice(CollectionPrefix.length));
        else if (key.startsWith(RequestPrefix)) requestIds.push(key.slice(RequestPrefix.length));
    }
    return {collectionIds, requestIds};
}

/** The keys from `from` to `to` inclusive, in the order the rows are shown; just `to` when `from` is not shown. */
export function keyRange(ordered: string[], from: string, to: string): string[] {
    const start = ordered.indexOf(from);
    const end = ordered.indexOf(to);
    if (end < 0) return [];
    if (start < 0) return [to];
    return ordered.slice(Math.min(start, end), Math.max(start, end) + 1);
}
