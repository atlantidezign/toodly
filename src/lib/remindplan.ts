/** Logica pura dei promemoria programmati nel sistema (Android): cosa programmare, annullare o dare subito. */

export interface Reminder {
	/** cambia se cambiano scadenza, orario o anticipo del task */
	key: string;
	/** istante del promemoria (ms) */
	at: number;
	title: string;
	body: string;
}
/** Quanto è stato consegnato al sistema, per chiave. */
export type Planned = Record<string, { id: number; at: number; title: string; body: string }>;

/** Android accetta al più 500 allarmi per app: si programmano solo i più vicini. */
export const MAX_PLANNED = 200;
/** margine sotto il quale non si programma più: l'istante passerebbe mentre la richiesta è in viaggio */
export const MIN_LEAD_MS = 2000;

/** Id numerico (31 bit, mai 0) della notifica: stabile per la stessa chiave. */
export function notificationId(key: string): number {
	let h = 0x811c9dc5;
	for (let i = 0; i < key.length; i++) h = Math.imul(h ^ key.charCodeAt(i), 0x01000193);
	return (h >>> 1) || 1;
}

export interface Plan {
	schedule: (Reminder & { id: number })[];
	/** id da annullare (solo quelli ancora da suonare: annullare toglierebbe anche una notifica già visibile) */
	cancel: number[];
	/** il loro istante è passato senza che il sistema li avesse in programma: da mostrare subito */
	missed: Reminder[];
	/** chiavi che il sistema ha già mostrato */
	delivered: string[];
	planned: Planned;
}

/**
 * `wanted`: i promemoria dei task aperti; `planned`: ciò che il sistema ha già; `seen`: chiavi già notificate.
 * `graceMs`: oltre questo ritardo un promemoria mai programmato non si mostra più; `keepMs`: per quanto si ricorda
 * ciò che è già suonato.
 */
export function planReminders(wanted: Reminder[], planned: Planned, seen: Record<string, number>, now: number, graceMs: number, keepMs: number): Plan {
	const next = wanted
		.filter((r) => r.at > now + MIN_LEAD_MS && !seen[r.key])
		.sort((a, b) => a.at - b.at || a.key.localeCompare(b.key))
		.slice(0, MAX_PLANNED);
	const keys = new Set(next.map((r) => r.key));
	const out: Plan = { schedule: [], cancel: [], missed: [], delivered: [], planned: {} };

	for (const [key, p] of Object.entries(planned)) {
		if (p.at <= now) {
			out.delivered.push(key);
			if (now - p.at < keepMs) out.planned[key] = p;
		} else if (!keys.has(key)) out.cancel.push(p.id);
	}
	for (const r of next) {
		const id = notificationId(r.key);
		const p = planned[r.key];
		if (!p || p.at !== r.at || p.title !== r.title || p.body !== r.body) out.schedule.push({ ...r, id });
		out.planned[r.key] = { id, at: r.at, title: r.title, body: r.body };
	}
	for (const r of wanted) {
		const age = now - r.at;
		if (age >= 0 && age <= graceMs && !seen[r.key] && !(planned[r.key]?.at <= now)) out.missed.push(r);
	}
	return out;
}
