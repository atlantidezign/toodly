/** Logica pura dell'elenco del vault: ordinamento delle voci e segnalazioni sulle password. */
import type { VaultAuditFinding, VaultHeader } from './vault';

export type VaultSortKey = 'title' | 'username' | 'url' | 'updated' | 'group';
export interface VaultSort {
	key: VaultSortKey;
	dir: 1 | -1;
}
export const SORT_KEYS: VaultSortKey[] = ['title', 'username', 'url', 'updated', 'group'];
export const DEFAULT_SORT: VaultSort = { key: 'title', dir: 1 };

/** Indirizzo come si mostra in elenco: senza protocollo, «www.» e barra finale. */
export function shortUrl(url: string): string {
	return url.replace(/^https?:\/\/(www\.)?/i, '').replace(/\/$/, '');
}

/** Clic su un'intestazione: la stessa colonna inverte il verso; le date partono dalla più recente. */
export function nextSort(cur: VaultSort, key: VaultSortKey): VaultSort {
	if (cur.key === key) return { key, dir: cur.dir === 1 ? -1 : 1 };
	return { key, dir: key === 'updated' ? -1 : 1 };
}

/** Copia ordinata; i valori vuoti restano in fondo in entrambi i versi, a parità decide il titolo. */
export function sortEntries(list: VaultHeader[], sort: VaultSort, groupPath: (id: string | null) => string): VaultHeader[] {
	const value = (e: VaultHeader): string =>
		sort.key === 'title' ? e.title : sort.key === 'username' ? e.username : sort.key === 'url' ? shortUrl(e.url) : sort.key === 'updated' ? e.updated_at : groupPath(e.parent_id);
	return [...list].sort((a, b) => {
		const x = value(a);
		const y = value(b);
		if (!x !== !y) return x ? -1 : 1;
		return x.localeCompare(y) * sort.dir || a.title.localeCompare(b.title);
	});
}

export type VaultIssue = 'reused' | 'weak' | 'pattern';

export function issuesOf(f: VaultAuditFinding): VaultIssue[] {
	const out: VaultIssue[] = [];
	if (f.reused.length) out.push('reused');
	if (f.weak) out.push('weak');
	if (f.site || f.similar.length) out.push('pattern');
	return out;
}

/** Firma di ciò che si è scelto di ignorare: cambiando password (`since`) la segnalazione ritorna. */
export function ignoreMark(f: VaultAuditFinding): string {
	return `${f.since}|${issuesOf(f).join(',')}`;
}

/** Ignorata se la password è la stessa e non è comparso un tipo di problema nuovo. */
export function isIgnored(f: VaultAuditFinding, mark: string | undefined): boolean {
	if (!mark) return false;
	const [since, kinds = ''] = mark.split('|');
	const known = kinds.split(',');
	return since === f.since && issuesOf(f).every((k) => known.includes(k));
}
