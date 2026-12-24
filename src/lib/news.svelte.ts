/** Novità arrivate con la sincronizzazione e non ancora viste: elenco (tenuto da Rust, `sync/news.rs`), avviso e numero sulle icone. */
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getAllWindows } from '@tauri-apps/api/window';
import { isPermissionGranted, sendNotification } from '@tauri-apps/plugin-notification';
import { store } from './store.svelte';
import { ui, showToast, toast } from './nav.svelte';
import { uiprefs } from './uiprefs.svelte';
import { vault } from './vault.svelte';
import { vaultApi } from './vault';
import { ensureNotificationPermission } from './reminders.svelte';
import { isMobile } from './platform';
import { setTrayBadge } from './badgeicon';
import { t } from './i18n.svelte';
import { notes, noteTitle } from './memos.svelte';
import { KINDS, newsKey, summary, type NewsItem, type NewsKey, type NewsKind } from './newslogic';

export const news = $state<{ items: NewsItem[] }>({ items: [] });

/** Identificativi non ancora visti, per i pallini nelle righe (i task solo del set aperto). */
const taskIds = $derived(new Set(news.items.filter((i) => i.kind === 'task' && i.store === ui.datasetId).map((i) => i.id)));
const vaultIds = $derived(new Set(news.items.filter((i) => i.kind === 'vault').map((i) => i.id)));
const memoIds = $derived(new Set(news.items.filter((i) => i.kind === 'memo').map((i) => i.id)));
const idsOf = (kind: NewsKind) => (kind === 'task' ? taskIds : kind === 'vault' ? vaultIds : memoIds);
export const isNews = (kind: NewsKind, id: string) => idsOf(kind).has(id);
export const newsIn = (kind: NewsKind) => idsOf(kind).size;

let reads = 0;
async function refresh() {
	const run = ++reads;
	try {
		const list = await invoke<NewsItem[]>('news_list');
		if (run === reads) news.items = list.filter((i) => i.kind in KINDS);
	} catch {
		/* fuori da Tauri non ci sono novità */
	}
}

/** Segna come visti; ciò che non era una novità si ignora. */
export function markSeen(keys: NewsKey[]) {
	const want = new Set(keys.map(newsKey));
	const hit = news.items.filter((i) => want.has(newsKey(i)));
	if (!hit.length) return;
	news.items = news.items.filter((i) => !want.has(newsKey(i)));
	invoke('news_seen', { keys: hit.map(({ kind, store, id }) => ({ kind, store, id })) }).catch((e) => console.error(e));
}
export const seenTasks = (ids: string[]) => markSeen(ids.map((id) => ({ kind: 'task', store: ui.datasetId ?? '', id })));
export const seenVault = (ids: string[]) => markSeen(ids.map((id) => ({ kind: 'vault', store: '', id })));
export const seenMemos = (ids: string[]) => markSeen(ids.map((id) => ({ kind: 'memo', store: '', id })));

/** Ponte Android (scripts/android-setup.mjs): notifica silenziosa col numero, da cui il launcher ricava il numero sull'icona. */
interface NewsBridge {
	set(count: number, channel: string, title: string, body: string): void;
}
const bridge = () => (globalThis as { ToodlyNews?: NewsBridge }).ToodlyNews;
const ASKED_KEY = 'toodly-internal.newsAsked';

/** Android: il permesso di notificare serve anche per il numero sull'icona. Si chiede una volta, alla prima novità. */
async function askOnce() {
	try {
		if (localStorage.getItem(ASKED_KEY)) return;
		localStorage.setItem(ASKED_KEY, '1');
	} catch {
		return;
	}
	await ensureNotificationPermission();
}

async function updatePhoneIcon(items: NewsItem[]) {
	const b = bridge();
	if (!b) return;
	if (items.length) await askOnce();
	b.set(items.length, t('Novità dalla sincronizzazione'), t('Novità dalla sincronizzazione'), items.length ? summary(items, t) : '');
}

/** Messaggio nell'app; se ce n'è già uno a schermo aspetta che finisca. */
function say(text: string, tries = 20) {
	if (toast.msg && tries > 0) return void setTimeout(() => say(text, tries - 1), 500);
	showToast(text, { label: t('Vedi'), run: () => void (ui.newsOpen = true) }, 7000);
}

/** Una sincronizzazione tocca un set alla volta: si aspetta un attimo e si avvisa una volta sola. */
const GATHER_MS = 1200;
function gather(tell: (items: NewsItem[]) => void): (added: NewsItem[]) => void {
	let pending: NewsItem[] = [];
	let timer: ReturnType<typeof setTimeout> | undefined;
	return (added) => {
		if (!added.length) return;
		pending.push(...added);
		clearTimeout(timer);
		timer = setTimeout(() => {
			const items = pending;
			pending = [];
			if (uiprefs.showNews) tell(items);
		}, GATHER_MS);
	};
}

/** L'elenco a schermo può essere più vecchio delle novità appena arrivate: prima di toglierne una si rilegge. */
async function dropVaultLeftovers() {
	const ids = [...vaultIds];
	const list = await vaultApi.list().catch(() => null);
	if (!list) return; // bloccato nel frattempo
	const entries = new Set(list.filter((h) => h.kind === 'entry').map((h) => h.id));
	seenVault(ids.filter((id) => !entries.has(id)));
}

/** Da chiamare una volta in ogni finestra dell'app. */
export function startNews(): () => void {
	const arrived = gather((items) => {
		// se nel frattempo è già stato visto (era aperto), non si avvisa
		const open = new Set(news.items.map(newsKey));
		const left = items.filter((i) => open.has(newsKey(i)));
		if (left.length && (isMobile ? document.visibilityState === 'visible' : document.hasFocus())) say(t('Arrivati con la sincronizzazione: {what}', { what: summary(left, t) }));
	});
	let off: (() => void) | undefined;
	let dead = false;
	listen<NewsItem[]>('news-changed', async (e) => {
		await refresh();
		arrived(e.payload);
	})
		.then((u) => (dead ? u() : (off = u)))
		.catch(() => {});
	void refresh();
	const stop = $effect.root(() => {
		// ciò che è aperto davanti agli occhi è visto
		$effect(() => {
			const id = ui.selectedTaskId;
			if (id && taskIds.has(id)) seenTasks([id]);
		});
		// a vault aperto si scopre quali novità non esistono più o sono gruppi: quelle non si contano
		$effect(() => {
			if (!vault.status?.unlocked || vault.loading || !vault.headers.length) return;
			const entries = new Set(vault.headers.filter((h) => h.kind === 'entry').map((h) => h.id));
			if ([...vaultIds].some((id) => !entries.has(id))) void dropVaultLeftovers();
		});
		$effect(() => {
			const items = uiprefs.showNews ? news.items : [];
			if (isMobile) void updatePhoneIcon($state.snapshot(items) as NewsItem[]);
		});
	});
	return () => {
		dead = true;
		off?.();
		stop();
	};
}

/**
 * Icona del tray e notifica di sistema. Le tiene la finestra del Quick Add: è una sola ed esiste (nascosta) anche
 * quando toodly è ridotto nel tray senza altre finestre.
 */
export function startTrayNews(): () => void {
	const arrived = gather(async (items) => {
		// con una finestra davanti basta il messaggio nell'app
		const focused = await getAllWindows()
			.then((l) => Promise.all(l.map((w) => w.isFocused())))
			.catch(() => [false]);
		if (focused.some(Boolean)) return;
		try {
			if (await isPermissionGranted()) sendNotification({ title: t('Novità dalla sincronizzazione'), body: summary(items, t) });
		} catch (e) {
			console.error(e);
		}
	});
	let off: (() => void) | undefined;
	let dead = false;
	listen<NewsItem[]>('news-changed', async (e) => {
		await refresh();
		arrived(e.payload);
	})
		.then((u) => (dead ? u() : (off = u)))
		.catch(() => {});
	void refresh();
	const stop = $effect.root(() => {
		$effect(() => {
			const items = uiprefs.showNews ? news.items : [];
			void setTrayBadge(items.length, items.length ? `toodly - ${t('novità')}: ${summary(items, t)}` : 'toodly');
		});
	});
	return () => {
		dead = true;
		off?.();
		stop();
	};
}

/** Titoli delle novità della finestra: i task del set aperto, le note e le voci del vault, se è sbloccato. */
export function newsTitle(i: NewsItem): string | null {
	if (i.kind === 'task') return i.store === ui.datasetId ? (store.byId.get(i.id)?.title ?? null) : null;
	if (i.kind === 'memo') {
		const n = notes.list.find((x) => x.id === i.id);
		return n ? noteTitle(n) : null;
	}
	return vault.headers.find((h) => h.id === i.id)?.title ?? null;
}
