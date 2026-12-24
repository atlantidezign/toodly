/** Stato delle note in questa finestra: elenco, nota aperta, preferenze di vista. */
import { listen } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { isMobile } from './platform';
import { takeShared } from './share';
import { memoApi, type MemoHead } from './memos';
import { parsePreview, type MemoSort } from './memodoc';
import { t } from './i18n.svelte';
import { showToast, go, askConfirm } from './nav.svelte';

const SORT_KEY = 'toodly.noteSort';
const VIEW_KEY = 'toodly.noteView';
const read = (k: string) => {
	try {
		return localStorage.getItem(k);
	} catch {
		return null;
	}
};

/** Contenuto di partenza di una nota nuova (es. ricevuta con «Condividi»). */
export interface NoteSeed {
	title?: string;
	md?: string;
}

export const notes = $state<{
	list: MemoHead[];
	trash: MemoHead[];
	loaded: boolean;
	/** nota aperta: identificativo, oppure nuova con il suo contenuto di partenza */
	open: { id: string; isNew: boolean; seed: NoteSeed } | null;
	/** cambia a ogni modifica dell'archivio (anche da un'altra finestra o dalla sincronizzazione) */
	tick: number;
	sort: MemoSort;
	view: 'rows' | 'grid';
}>({
	list: [],
	trash: [],
	loaded: false,
	open: null,
	tick: 0,
	sort: (['d-', 'd+', 't+', 't-'].includes(read(SORT_KEY) ?? '') ? read(SORT_KEY) : 'd-') as MemoSort,
	view: read(VIEW_KEY) === 'grid' ? 'grid' : 'rows'
});

export function setNoteSort(s: MemoSort) {
	notes.sort = s;
	try {
		localStorage.setItem(SORT_KEY, s);
	} catch {}
}
export function setNoteView(v: 'rows' | 'grid') {
	notes.view = v;
	try {
		localStorage.setItem(VIEW_KEY, v);
	} catch {}
}

let reads = 0;
export async function loadNotes() {
	const run = ++reads;
	try {
		const [list, trash] = await Promise.all([memoApi.list(false), memoApi.list(true)]);
		if (run !== reads) return;
		notes.list = list;
		notes.trash = trash;
		notes.loaded = true;
	} catch (e) {
		console.error(e);
	}
}

/** Desktop: «Nuova nota» dalla scorciatoia globale o dal tray (solo alla finestra scelta dal backend). */
function startShortcut(): () => void {
	const take = () =>
		invoke<boolean>('take_new_note')
			.then((yes) => yes && newNote())
			.catch(() => {});
	let off: (() => void) | undefined;
	let dead = false;
	try {
		getCurrentWebviewWindow()
			.listen('new-note', take)
			.then((u) => (dead ? u() : (off = u)))
			.catch(() => {});
	} catch {
		/* fuori da Tauri */
	}
	void take();
	return () => {
		dead = true;
		off?.();
	};
}

/** Android: ciò che un'altra app manda con «Condividi → toodly» diventa una nota nuova. */
function startShare(): () => void {
	const take = () => {
		const seed = takeShared();
		if (seed) newNote(seed);
	};
	const visible = () => document.visibilityState === 'visible' && take();
	document.addEventListener('visibilitychange', visible);
	window.addEventListener('toodly-share', take);
	take();
	return () => {
		document.removeEventListener('visibilitychange', visible);
		window.removeEventListener('toodly-share', take);
	};
}

/** Da chiamare una volta in ogni finestra dell'app. */
export function startNotes(): () => void {
	let off: (() => void) | undefined;
	let dead = false;
	listen('memos-changed', () => {
		notes.tick++;
		void loadNotes();
	})
		.then((u) => (dead ? u() : (off = u)))
		.catch(() => {});
	void loadNotes();
	const stopSeed = isMobile ? startShare() : startShortcut();
	return () => {
		dead = true;
		off?.();
		stopSeed();
	};
}

export const newNoteId = () => crypto.randomUUID().replaceAll('-', '');

export function newNote(seed: NoteSeed = {}) {
	go({ scope: 'notes' });
	notes.open = { id: newNoteId(), isNew: true, seed };
}
export function openNote(id: string) {
	notes.open = { id, isNew: false, seed: {} };
}

/** Titolo mostrato: quello scritto, altrimenti l'inizio del testo. */
export function noteTitle(n: { title: string; text: string; preview: string }): string {
	if (n.title.trim()) return n.title.trim();
	if (n.text) return n.text.length > 46 ? n.text.slice(0, 46) + '…' : n.text;
	const p = parsePreview(n.preview);
	return p.d ? t('Disegno senza titolo') : p.img ? t('Immagine senza titolo') : t('Nota senza titolo');
}

/** Domanda veloce prima di spostare una nota nel cestino. */
export function askTrash(run: () => void | Promise<void>) {
	askConfirm({ title: t('Sposto nel cestino?'), message: t('La nota resta nel cestino per 30 giorni.'), label: t('Sì, sposta'), run });
}

export async function trashNote(id: string) {
	await memoApi.trash(id);
	showToast(t('Nota nel cestino per 30 giorni'), { label: t('Annulla'), run: () => void memoApi.restore(id) }, 6000);
}
