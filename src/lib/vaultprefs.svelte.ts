/** Come si guarda il vault su questo dispositivo: sezioni chiuse, ordinamento, segnalazioni ignorate. Solo id, mai segreti. */
import { DEFAULT_SORT, SORT_KEYS, ignoreMark, nextSort, type VaultSort, type VaultSortKey } from './vaultview';
import type { VaultAuditFinding } from './vault';

const KEY_CLOSED = 'toodly.vaultClosed';
const KEY_SORT = 'toodly.vaultSort';
const KEY_IGNORED = 'toodly.vaultIgnored';

function read(key: string): unknown {
	try {
		return JSON.parse(localStorage.getItem(key) ?? 'null');
	} catch {
		return null;
	}
}
function write(key: string, v: unknown) {
	try {
		localStorage.setItem(key, JSON.stringify(v));
	} catch {}
}

function loadClosed(): string[] {
	const v = read(KEY_CLOSED);
	return Array.isArray(v) ? v.filter((x) => typeof x === 'string') : [];
}
function loadSort(): VaultSort {
	const v = read(KEY_SORT) as VaultSort | null;
	return v && SORT_KEYS.includes(v.key) && (v.dir === 1 || v.dir === -1) ? { key: v.key, dir: v.dir } : DEFAULT_SORT;
}
function loadIgnored(): Record<string, string> {
	const v = read(KEY_IGNORED);
	return v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, string>) : {};
}

export const vaultPrefs = $state({ closed: loadClosed(), sort: loadSort(), ignored: loadIgnored() });

export function setClosed(ids: string[]) {
	vaultPrefs.closed = ids;
	write(KEY_CLOSED, ids);
}
export function toggleClosed(id: string) {
	setClosed(vaultPrefs.closed.includes(id) ? vaultPrefs.closed.filter((x) => x !== id) : [...vaultPrefs.closed, id]);
}
export function sortBy(key: VaultSortKey) {
	vaultPrefs.sort = nextSort(vaultPrefs.sort, key);
	write(KEY_SORT, vaultPrefs.sort);
}
export function ignoreFinding(f: VaultAuditFinding) {
	vaultPrefs.ignored = { ...vaultPrefs.ignored, [f.id]: ignoreMark(f) };
	write(KEY_IGNORED, vaultPrefs.ignored);
}
export function restoreFinding(id: string) {
	const { [id]: _, ...rest } = vaultPrefs.ignored;
	void _;
	vaultPrefs.ignored = rest;
	write(KEY_IGNORED, rest);
}
