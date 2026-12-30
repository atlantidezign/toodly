/** Come si guarda il vault su questo dispositivo: sezioni chiuse, ordinamento, segnalazioni ignorate, età da segnalare. Solo id, mai segreti. */
import { ignoreMark, nextSort, parseView, viewState, type VaultSortKey, type VaultViewState } from './vaultview';
import type { VaultAuditFinding } from './vault';
import { loadFilePref, saveFilePref } from './filepref';

const KEY_CLOSED = 'toodly.vaultClosed';
const KEY_SORT = 'toodly.vaultSort';
const KEY_IGNORED = 'toodly.vaultIgnored';
const KEY_OLD = 'toodly.vaultOldAfter';

function read(key: string): unknown {
	try {
		return JSON.parse(localStorage.getItem(key) ?? 'null');
	} catch {
		return null;
	}
}
const hasLocal = () => [KEY_CLOSED, KEY_SORT, KEY_IGNORED, KEY_OLD].some((k) => read(k) !== null);

export const vaultPrefs = $state<VaultViewState>(viewState(read(KEY_CLOSED), read(KEY_SORT), read(KEY_IGNORED), read(KEY_OLD)));

let changes = 0;
function save() {
	changes++;
	const { closed, sort, ignored, oldAfter } = vaultPrefs;
	try {
		localStorage.setItem(KEY_CLOSED, JSON.stringify(closed));
		localStorage.setItem(KEY_SORT, JSON.stringify(sort));
		localStorage.setItem(KEY_IGNORED, JSON.stringify(ignored));
		localStorage.setItem(KEY_OLD, JSON.stringify(oldAfter));
	} catch {}
	saveFilePref('vault-view', JSON.stringify({ closed, sort, ignored, oldAfter }));
}

// all'avvio il file prevale sul localStorage; se non c'è ancora, ci si copia quanto già salvato
const before = changes;
void loadFilePref('vault-view').then((text) => {
	if (changes !== before) return; // nel frattempo l'utente ha già scelto
	const saved = parseView(text);
	if (saved) Object.assign(vaultPrefs, saved);
	else if (hasLocal()) save();
});

export function setOldAfter(months: number) {
	vaultPrefs.oldAfter = months;
	save();
}
export function setClosed(ids: string[]) {
	vaultPrefs.closed = ids;
	save();
}
export function toggleClosed(id: string) {
	setClosed(vaultPrefs.closed.includes(id) ? vaultPrefs.closed.filter((x) => x !== id) : [...vaultPrefs.closed, id]);
}
export function sortBy(key: VaultSortKey) {
	vaultPrefs.sort = nextSort(vaultPrefs.sort, key);
	save();
}
export function ignoreFinding(f: VaultAuditFinding) {
	vaultPrefs.ignored = { ...vaultPrefs.ignored, [f.id]: ignoreMark(f) };
	save();
}
export function restoreFinding(id: string) {
	const { [id]: _, ...rest } = vaultPrefs.ignored;
	void _;
	vaultPrefs.ignored = rest;
	save();
}
