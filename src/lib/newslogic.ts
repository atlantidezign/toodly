/** Logica pura delle novità arrivate con la sincronizzazione (senza Tauri, così si prova da sola). */

/** `memo` sono le note; un tipo nuovo si aggiunge in `KINDS` e dove Rust registra le novità. */
export type NewsKind = 'task' | 'vault' | 'memo';
export interface NewsItem {
	kind: NewsKind;
	/** set di dati; vuoto per il vault e le note */
	store: string;
	id: string;
	what: 'new' | 'changed';
	at: string;
}
export type NewsKey = Pick<NewsItem, 'kind' | 'store' | 'id'>;

/** Testi per tipo, al singolare e al plurale (chiavi di traduzione). */
export const KINDS: Record<NewsKind, { one: string; many: string }> = {
	task: { one: '1 todo', many: '{n} todo' },
	vault: { one: '1 password', many: '{n} password' },
	memo: { one: '1 nota', many: '{n} note' }
};

export const newsKey = (k: NewsKey) => `${k.kind}|${k.store}|${k.id}`;

/** «2 todo, 1 password»: quanti elementi diversi per tipo. */
export function summary(items: NewsKey[], t: (key: string, params?: Record<string, number>) => string): string {
	const ids = new Map<NewsKind, Set<string>>();
	for (const i of items) {
		if (!KINDS[i.kind]) continue;
		if (!ids.has(i.kind)) ids.set(i.kind, new Set());
		ids.get(i.kind)!.add(newsKey(i));
	}
	return (Object.keys(KINDS) as NewsKind[])
		.filter((k) => ids.has(k))
		.map((k) => {
			const n = ids.get(k)!.size;
			return n === 1 ? t(KINDS[k].one) : t(KINDS[k].many, { n });
		})
		.join(', ');
}

/**
 * Che cosa scrivere nel cerchietto della barra delle applicazioni. Le novità hanno la precedenza e portano il «+»,
 * così non si confondono con il numero dei task scaduti e di oggi.
 */
export function badgeText(news: number, due: number): string {
	if (news > 0) return news > 9 ? '9+' : `+${news}`;
	return due > 99 ? '99+' : due > 0 ? String(due) : '';
}

/** Nel tray l'icona è minuscola: una cifra sola. */
export const trayText = (news: number) => (news <= 0 ? '' : news > 9 ? '9+' : String(news));
