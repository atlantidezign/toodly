import { isPermissionGranted, requestPermission, sendNotification } from '@tauri-apps/plugin-notification';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { untrack } from 'svelte';
import { store } from './store.svelte';
import { uiprefs } from './uiprefs.svelte';
import { relativeDay, formatDayShort, diffDays, toISO } from './dates';
import { listDatasets } from './datasets';
import { openWorkspaceDb } from './db';
import { planReminders, type Planned, type Reminder } from './remindplan';
import { showToast } from './nav.svelte';
import { t } from './i18n.svelte';
import type { Task } from './types';

/**
 * Su Android i promemoria si programmano nel sistema (suonano anche ad app chiusa): vedi `syncNative`.
 * Altrove: ogni finestra controlla i task del proprio set; l'elenco di quelli già notificati sta in
 * localStorage (condiviso tra finestre) per non ripetere la stessa notifica. Funziona finché l'app è in
 * esecuzione (anche nel tray) e solo per i set aperti in una finestra.
 */
const native = typeof navigator !== 'undefined' && /Android/i.test(navigator.userAgent);
const PLANNED_KEY = 'toodly-internal.scheduled';
const KEY = 'toodly-internal.reminded';
const TICK_MS = 20_000;
/** oltre questo ritardo un promemoria non viene più notificato (app chiusa a lungo) */
const GRACE_MS = 12 * 3600 * 1000;
const KEEP_MS = 3 * 24 * 3600 * 1000;

type Seen = Record<string, number>;
function readSeen(): Seen {
	try {
		return JSON.parse(localStorage.getItem(KEY) ?? '{}') ?? {};
	} catch {
		return {};
	}
}
function writeSeen(m: Seen) {
	try {
		localStorage.setItem(KEY, JSON.stringify(m));
	} catch {}
}

/** Istante di inizio del task: scadenza + orario (senza orario vale l'ora predefinita dei task «tutto il giorno»). */
export function startInstant(task: Task): Date | null {
	if (!task.due_date) return null;
	const [y, m, d] = task.due_date.split('-').map(Number);
	const [hh, mm] = (task.start_time ?? uiprefs.allDayTime).split(':').map(Number);
	return new Date(y, m - 1, d, hh || 0, mm || 0);
}
export function reminderTime(task: Task): Date | null {
	if (task.remind_min == null || task.completed) return null;
	const s = startInstant(task);
	return s ? new Date(s.getTime() - task.remind_min * 60000) : null;
}
type Timed = Pick<Task, 'id' | 'due_date' | 'start_time' | 'remind_min'>;
const keyOf = (task: Timed) => `${task.id}|${task.due_date}|${task.start_time ?? ''}|${task.remind_min}`;

/** Chiede il permesso di notificare (da un gesto dell'utente). Restituisce true se concesso. */
export async function ensureNotificationPermission(): Promise<boolean> {
	try {
		if (await isPermissionGranted()) return true;
		return (await requestPermission()) === 'granted';
	} catch {
		return false;
	}
}

async function notify(title: string, body: string) {
	try {
		if (await isPermissionGranted()) {
			sendNotification({ title, body });
			return;
		}
	} catch {
		/* plugin non disponibile: si ripiega sul messaggio nell'app */
	}
	showToast(`${title} — ${body}`, null, 9000);
}

function bodyOf(task: Task): string {
	const when = task.due_date ? relativeDay(task.due_date) + (task.start_time ? ' ' + task.start_time : '') : '';
	const list = store.listOf(task.list_id)?.name;
	return [when, list].filter(Boolean).join(' · ') || t('Promemoria');
}

/** Notifica di prova (Impostazioni). */
export async function testNotification() {
	const ok = await ensureNotificationPermission();
	if (!ok) showToast(t('Notifiche non consentite dal sistema'));
	await notify('toodly', t('Le notifiche funzionano'));
}

function tick() {
	if (!uiprefs.remindersEnabled || !store.ready) return;
	const now = Date.now();
	const seen = readSeen();
	for (const task of store.tasks) {
		const at = reminderTime(task);
		if (!at) continue;
		const age = now - at.getTime();
		if (age < 0 || age > GRACE_MS) continue;
		const key = keyOf(task);
		if (seen[key]) continue;
		const fire = () => {
			const cur = readSeen();
			if (cur[key]) return;
			cur[key] = Date.now();
			writeSeen(cur);
			notify(task.title, bodyOf(task));
		};
		// piccolo ritardo casuale e nuovo controllo: due finestre non notificano lo stesso promemoria. Nella tray la
		// finestra è una sola e il sistema rallenta i timer delle pagine nascoste (fino a un minuto): niente attesa
		if (document.hidden) fire();
		else setTimeout(fire, Math.random() * 700);
	}
	// pulizia delle voci vecchie
	let dirty = false;
	for (const [k, at] of Object.entries(seen)) if (now - at > KEEP_MS) (delete seen[k], (dirty = true));
	if (dirty) writeSeen(seen);
}

// ---------- Android: promemoria programmati nel sistema ----------

type Row = Task & { list_name: string | null };

/** I promemoria di tutti i set di dati, non solo di quello aperto. */
async function allReminders(): Promise<Reminder[]> {
	const out: Reminder[] = [];
	// già notificati da una versione precedente (chiave senza il set): non si ripetono
	const before = readSeen();
	for (const ds of await listDatasets()) {
		const db = await openWorkspaceDb(ds.id);
		const rows = await db.select<Row[]>(
			`SELECT t.id, t.title, t.due_date, t.start_time, t.remind_min, t.completed, l.name AS list_name
			 FROM tasks t LEFT JOIN lists l ON l.id = t.list_id
			 WHERE t.completed = 0 AND t.remind_min IS NOT NULL AND t.due_date IS NOT NULL`
		);
		for (const task of rows) {
			const at = reminderTime({ ...task, completed: false });
			if (!at || before[keyOf(task)]) continue;
			// il testo si legge quando la notifica compare: «oggi» e «domani» vanno riferiti a quel giorno
			const days = diffDays(task.due_date!, toISO(at));
			const day = days === 0 ? t('Oggi') : days === 1 ? t('Domani') : formatDayShort(task.due_date!);
			const when = day + (task.start_time ? ' ' + task.start_time : '');
			out.push({ key: `${ds.id}|${keyOf(task)}`, at: at.getTime(), title: task.title, body: [when, task.list_name].filter(Boolean).join(' · ') });
		}
	}
	return out;
}

function readPlanned(): Planned {
	try {
		return JSON.parse(localStorage.getItem(PLANNED_KEY) ?? '{}') ?? {};
	} catch {
		return {};
	}
}

let asked = false;
let running: Promise<void> | null = null;
let again = false;

async function planNative() {
	const wanted = uiprefs.remindersEnabled ? await allReminders() : [];
	const planned = readPlanned();
	if (!wanted.length && !Object.keys(planned).length) return;
	let granted = await isPermissionGranted();
	// promemoria arrivati dal PC: il permesso va chiesto anche se qui non se ne è mai impostato uno
	if (!granted && !asked && wanted.length) {
		asked = true;
		granted = await ensureNotificationPermission();
	}
	const now = Date.now();
	const seen = readSeen();
	if (!granted) {
		// senza permesso resta l'avviso nell'app, come prima
		for (const r of planReminders(wanted, {}, seen, now, GRACE_MS, KEEP_MS).missed) {
			seen[r.key] = now;
			await notify(r.title, r.body);
		}
		writeSeen(seen);
		return;
	}
	const plan = planReminders(wanted, planned, seen, now, GRACE_MS, KEEP_MS);
	if (plan.cancel.length) await invoke('plugin:notification|cancel', { notifications: plan.cancel });
	if (plan.schedule.length) {
		// `batch` (e non `sendNotification`) le registra: il plugin le riprogramma dopo un riavvio del telefono
		await invoke('plugin:notification|batch', {
			notifications: plan.schedule.map((r) => ({
				id: r.id,
				title: r.title,
				body: r.body,
				icon: 'ic_toodly_news',
				autoCancel: true,
				schedule: { at: { date: new Date(r.at).toISOString(), repeating: false, allowWhileIdle: true } }
			}))
		});
	}
	for (const key of plan.delivered) seen[key] ??= now;
	for (const r of plan.missed) {
		seen[r.key] = now;
		await notify(r.title, r.body);
	}
	for (const [k, at] of Object.entries(seen)) if (now - at > KEEP_MS) delete seen[k];
	writeSeen(seen);
	try {
		localStorage.setItem(PLANNED_KEY, JSON.stringify(plan.planned));
	} catch {}
}

/** Allinea gli allarmi del sistema ai task; le chiamate ravvicinate si accodano, mai due insieme. */
function syncNative(): Promise<void> {
	if (running) {
		again = true;
		return running;
	}
	running = (async () => {
		do {
			again = false;
			await planNative().catch((e) => console.error('promemoria', e));
		} while (again);
		running = null;
	})();
	return running;
}

function startNative(): () => void {
	let timer: ReturnType<typeof setTimeout> | undefined;
	const soon = (ms = 1500) => {
		clearTimeout(timer);
		timer = setTimeout(() => store.ready && void syncNative(), ms);
	};
	const stopEffect = $effect.root(() => {
		$effect(() => {
			// tutto ciò che cambia un promemoria del set aperto, più le impostazioni
			void store.ready;
			void uiprefs.remindersEnabled;
			void uiprefs.allDayTime;
			let sig = '';
			for (const task of store.tasks) if (task.remind_min != null && !task.completed) sig += `${keyOf(task)}|${task.title};`;
			void sig;
			untrack(() => soon());
		});
	});
	// uscendo dall'app si programma subito: il sistema potrebbe sospendere i timer
	const hide = () => document.visibilityState === 'hidden' && store.ready && void syncNative();
	document.addEventListener('visibilitychange', hide);
	let unlisten: (() => void) | undefined;
	void listen('sync-applied', () => soon()).then((u) => (unlisten = u));
	const every = setInterval(() => soon(0), TICK_MS);
	return () => {
		stopEffect();
		document.removeEventListener('visibilitychange', hide);
		unlisten?.();
		clearInterval(every);
		clearTimeout(timer);
	};
}

/** Avvia il controllo periodico; restituisce la funzione che lo ferma. */
export function startReminders(): () => void {
	if (native) return startNative();
	const first = setTimeout(tick, 3000);
	const id = setInterval(tick, TICK_MS);
	return () => {
		clearTimeout(first);
		clearInterval(id);
	};
}
