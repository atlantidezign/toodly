/** Logica pura dello stato della sincronizzazione (senza Tauri, così si prova da sola). */

/** Nome che l'app dà al set creato al primo avvio (in una delle due lingue, eventualmente numerato). */
const FIRST_SET_NAME = /^(Dati principali|Main data)( \(\d+\))?$/i;

export interface CurrentSet {
	id: string;
	name: string;
	/** quanti elementi ha: task, note, filtri, gruppi */
	items: number;
	lists: number;
}

/**
 * Dopo una sincronizzazione: se il set aperto è quello vuoto del primo avvio e dall'altro dispositivo
 * ne è arrivato uno con dei task, dice quale aprire. `dropCurrent`: il set vuoto esiste solo qui e si
 * può eliminare.
 */
export function setToOpen(current: CurrentSet, synced: { id: string; tasks: number }[]): { open: string; dropCurrent: boolean } | null {
	if (current.items > 0 || current.lists > 1 || !FIRST_SET_NAME.test(current.name.trim())) return null;
	const mine = synced.find((s) => s.id === current.id);
	if (mine && mine.tasks > 0) return null;
	const full = synced.filter((s) => s.id !== current.id && s.tasks > 0);
	if (!full.length) return null;
	const best = full.find((s) => s.id === 'main') ?? full.reduce((a, b) => (b.tasks > a.tasks ? b : a));
	return { open: best.id, dropCurrent: !mine };
}

/** Un dispositivo che si è fatto vivo da poco (il telefono non tiene un collegamento aperto: contatta il PC quando sincronizza). */
export const RECENT_MS = 5 * 60_000;
export function seenRecently(lastSeen: string | null, now: number): boolean {
	if (!lastSeen) return false;
	const t = Date.parse(lastSeen);
	return !isNaN(t) && now - t < RECENT_MS;
}

/** Quanto tempo fa è avvenuto un contatto, in un'unità leggibile (`day`: oltre le 24 ore, meglio la data). */
export function since(lastSeen: string | null, now: number): { unit: 'never' | 'now' | 'min' | 'hour' | 'day'; n: number } {
	const t = lastSeen ? Date.parse(lastSeen) : NaN;
	if (isNaN(t)) return { unit: 'never', n: 0 };
	const min = Math.floor(Math.max(0, now - t) / 60_000);
	if (min < 1) return { unit: 'now', n: 0 };
	if (min < 60) return { unit: 'min', n: min };
	if (min < 24 * 60) return { unit: 'hour', n: Math.floor(min / 60) };
	return { unit: 'day', n: Math.floor(min / (24 * 60)) };
}

/** Il dispositivo abbinato che si è fatto vivo per ultimo. */
export function latestPeer<T extends { last_seen: string | null }>(peers: T[]): T | null {
	const at = (p: T) => (p.last_seen ? Date.parse(p.last_seen) || 0 : 0);
	return peers.length ? peers.reduce((a, b) => (at(b) > at(a) ? b : a)) : null;
}

/** Pallino del telefono: errore se un PC non ha risposto all'ultimo tentativo, ok se hanno risposto tutti. */
export function overallLink(ids: string[], links: Record<string, { state: string } | undefined>): 'ok' | 'error' | null {
	if (!ids.length) return null;
	if (ids.some((id) => links[id]?.state === 'error')) return 'error';
	return ids.every((id) => links[id]?.state === 'ok') ? 'ok' : null;
}

/** Intervalli (minuti) della sincronizzazione automatica; 0 = spenta. */
export const SYNC_EVERY = [0, 1, 5, 15, 30, 60] as const;
export const SYNC_EVERY_DEFAULT = 5;

export function parseEvery(stored: string | null): number {
	const n = stored === null || stored === '' ? NaN : Number(stored);
	return (SYNC_EVERY as readonly number[]).includes(n) ? n : SYNC_EVERY_DEFAULT;
}

/** È ora di sincronizzare? Solo con l'app in primo piano, contando dall'ultimo tentativo (anche manuale). */
export function autoDue(now: number, lastAttempt: number, minutes: number, visible: boolean): boolean {
	return visible && minutes > 0 && now - lastAttempt >= minutes * 60_000;
}
