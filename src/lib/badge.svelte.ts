import { untrack } from 'svelte';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { Image } from '@tauri-apps/api/image';
import { listDatasets } from './datasets';
import { openWorkspaceDb } from './db';
import { store } from './store.svelte';
import { uiprefs } from './uiprefs.svelte';
import { todayISO } from './dates';
import { news } from './news.svelte';
import { badgeText } from './newslogic';
import { drawOverlay, OVERLAY } from './badgeicon';

/**
 * Cerchietto sull'icona nella barra delle applicazioni: finché ci sono novità arrivate con la sincronizzazione e non
 * ancora viste, il loro numero con il «+»; altrimenti i task aperti scaduti o in scadenza oggi, sommati su tutti i
 * set di dati. Sempre nel viola di toodly.
 * Windows: icona sovrapposta (overlay) disegnata qui con un canvas; macOS/Linux: contatore del badge.
 */
const REFRESH_MS = 60_000;
const isWindows = typeof navigator !== 'undefined' && /Win/i.test(navigator.platform);

type Count = { late: number; today: number };
let lastKey = '';

async function countAll(): Promise<Count> {
	const day = todayISO();
	const sets = await listDatasets().catch(() => []);
	let late = 0;
	let today = 0;
	for (const ds of sets) {
		try {
			const db = await openWorkspaceDb(ds.id);
			const rows = await db.select<{ late: number | null; today: number | null }[]>(
				`SELECT SUM(CASE WHEN due_date < $1 THEN 1 ELSE 0 END) AS late, SUM(CASE WHEN due_date = $1 THEN 1 ELSE 0 END) AS today
				 FROM tasks WHERE completed = 0 AND due_date IS NOT NULL AND due_date <= $1`,
				[day]
			);
			late += rows[0]?.late ?? 0;
			today += rows[0]?.today ?? 0;
		} catch {
			/* set non leggibile: lo si salta */
		}
	}
	return { late, today };
}

async function apply(c: Count | null) {
	const due = c ? c.late + c.today : 0;
	const fresh = uiprefs.showNews ? news.items.length : 0;
	const key = badgeText(fresh, due);
	if (key === lastKey) return;
	lastKey = key;
	const win = getCurrentWindow();
	try {
		if (isWindows) await win.setOverlayIcon(key ? await Image.new(drawOverlay(key), OVERLAY, OVERLAY) : undefined);
		else await win.setBadgeCount(fresh || due || undefined);
	} catch (e) {
		lastKey = '';
		console.error(e);
	}
}

async function refresh() {
	if (!uiprefs.showBadge) return apply(null);
	await apply(await countAll());
}

/** Avvia l'aggiornamento (a intervalli e a ogni modifica dei task del set); restituisce la funzione che lo ferma. */
export function startBadge(): () => void {
	let timer: ReturnType<typeof setTimeout> | undefined;
	const later = (ms: number) => {
		clearTimeout(timer);
		timer = setTimeout(refresh, ms);
	};
	const stopEffect = $effect.root(() => {
		$effect(() => {
			void news.items.length;
			void uiprefs.showNews;
			untrack(() => later(200));
		});
		$effect(() => {
			// cambia ciò che conta (scadenze, completamenti, impostazione): ricalcolo poco dopo, a scrittura avvenuta
			const day = todayISO();
			void uiprefs.showBadge;
			let sig = 0;
			for (const t of store.tasks) if (!t.completed && t.due_date && t.due_date <= day) sig++;
			void sig;
			untrack(() => later(1500));
		});
	});
	const iv = setInterval(refresh, REFRESH_MS);
	later(2500);
	return () => {
		stopEffect();
		clearInterval(iv);
		clearTimeout(timer);
	};
}
