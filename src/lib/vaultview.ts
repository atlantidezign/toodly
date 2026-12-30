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

export type VaultIssue = 'reused' | 'weak' | 'pattern' | 'old';

/** Dopo quanti mesi senza cambiarla una password è «vecchia»; 0 = non si segnala. */
export const OLD_CHOICES = [0, 12, 24, 36, 60];
export const DEFAULT_OLD = 24;

/** Il giorno (AAAA-MM-GG) prima del quale una password è vecchia; null se non si controlla. */
export function oldBefore(months: number, today: Date): string | null {
	if (!months) return null;
	const d = new Date(Date.UTC(today.getFullYear(), today.getMonth() - months, today.getDate()));
	return d.toISOString().slice(0, 10);
}

export function issuesOf(f: VaultAuditFinding): VaultIssue[] {
	const out: VaultIssue[] = [];
	if (f.reused.length) out.push('reused');
	if (f.weak) out.push('weak');
	if (f.site || f.similar.length) out.push('pattern');
	if (f.old) out.push('old');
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

/** Come si guarda il vault: sezioni chiuse, ordinamento, segnalazioni ignorate, età da segnalare. */
export interface VaultViewState {
	closed: string[];
	sort: VaultSort;
	ignored: Record<string, string>;
	/** mesi: vedi `OLD_CHOICES` */
	oldAfter: number;
}

/** Ricostruisce lo stato da quanto salvato, scartando ciò che non è valido. */
export function viewState(closed: unknown, sort: unknown, ignored: unknown, oldAfter?: unknown): VaultViewState {
	const s = sort as VaultSort | null | undefined;
	return {
		closed: Array.isArray(closed) ? closed.filter((x): x is string => typeof x === 'string') : [],
		sort: s && SORT_KEYS.includes(s.key) && (s.dir === 1 || s.dir === -1) ? { key: s.key, dir: s.dir } : DEFAULT_SORT,
		ignored: ignored && typeof ignored === 'object' && !Array.isArray(ignored) ? (Object.fromEntries(Object.entries(ignored).filter(([, v]) => typeof v === 'string')) as Record<string, string>) : {},
		oldAfter: OLD_CHOICES.includes(oldAfter as number) ? (oldAfter as number) : DEFAULT_OLD
	};
}

/** Testo del file → stato; null se non è leggibile. */
export function parseView(text: string | null): VaultViewState | null {
	try {
		const v = JSON.parse(text ?? 'null');
		return v && typeof v === 'object' && !Array.isArray(v) ? viewState(v.closed, v.sort, v.ignored, v.oldAfter) : null;
	} catch {
		return null;
	}
}
