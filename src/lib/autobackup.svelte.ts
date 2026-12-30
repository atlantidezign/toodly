/**
 * Backup automatico periodico in una cartella scelta dall'utente.
 * Salva le parti scelte in Impostazioni → Dati → Backup e ripristino (`backupSelection`). Le altre impostazioni stanno in
 * `toodly-internal.*`; frequenza, cartella e numero di copie vanno anche nei «Dati dell'app» di un backup.
 */
import { invoke } from '@tauri-apps/api/core';
import { autoBackupTo, backupErrorText } from './backup';
import { backupSelection } from './uiprefs.svelte';

export type AutoMode = 'off' | 'daily' | 'weekly';

const K_MODE = 'toodly-internal.autoBackup';
const K_DIR = 'toodly-internal.autoBackupDir';
const K_KEEP = 'toodly-internal.autoBackupKeep';
const K_LAST = 'toodly-internal.autoBackupLast';
const K_LOCK = 'toodly-internal.autoBackupLock';
/** cartella di un backup ripristinato che su questo computer non c'è: si avvisa finché non se ne sceglie una */
const K_MISSING = 'toodly-internal.autoBackupMissingDir';

export const autoBackup = $state<{ mode: AutoMode; dir: string; keep: number; last: string | null; running: boolean; error: string; missingDir: string }>({
	mode: 'off',
	dir: '',
	keep: 7,
	last: null,
	running: false,
	error: '',
	missingDir: ''
});

function get(k: string): string | null {
	try {
		return localStorage.getItem(k);
	} catch {
		return null;
	}
}
function put(k: string, v: string) {
	try {
		localStorage.setItem(k, v);
	} catch {}
}

export function loadAutoBackup() {
	const m = get(K_MODE);
	autoBackup.mode = m === 'daily' || m === 'weekly' ? m : 'off';
	autoBackup.dir = get(K_DIR) ?? '';
	const k = Number(get(K_KEEP));
	autoBackup.keep = [3, 7, 14, 30].includes(k) ? k : 7;
	autoBackup.last = get(K_LAST);
	autoBackup.missingDir = get(K_MISSING) ?? '';
}

export function setAutoMode(m: AutoMode) {
	autoBackup.mode = m;
	put(K_MODE, m);
}
export function setAutoDir(d: string) {
	autoBackup.dir = d;
	put(K_DIR, d);
	autoBackup.missingDir = '';
	put(K_MISSING, '');
}
export function setAutoKeep(n: number) {
	autoBackup.keep = n;
	put(K_KEEP, String(n));
}

export interface AutoSettings {
	mode: AutoMode;
	dir: string;
	keep: number;
}

/** Le impostazioni da mettere nello zip (non l'ora dell'ultimo backup, che vale solo qui). */
export function autoSettings(): AutoSettings {
	loadAutoBackup();
	return { mode: autoBackup.mode, dir: autoBackup.dir, keep: autoBackup.keep };
}

/**
 * Ripristina le impostazioni di un backup. Una cartella che su questo computer non esiste non si usa:
 * resta quella attuale (se c'è) e la finestra Backup lo segnala.
 */
export async function restoreAutoSettings(s: Partial<AutoSettings>) {
	loadAutoBackup();
	if (s.mode === 'off' || s.mode === 'daily' || s.mode === 'weekly') setAutoMode(s.mode);
	if (typeof s.keep === 'number' && [3, 7, 14, 30].includes(s.keep)) setAutoKeep(s.keep);
	if (typeof s.dir !== 'string' || !s.dir) return;
	if (await invoke<boolean>('folder_exists', { path: s.dir })) setAutoDir(s.dir);
	else {
		autoBackup.missingDir = s.dir;
		put(K_MISSING, s.dir);
	}
}

const HOUR = 3600_000;
const interval = (m: AutoMode) => (m === 'weekly' ? 7 * 24 * HOUR - HOUR : m === 'daily' ? 24 * HOUR - HOUR : Infinity);

/** Esegue un backup ora. `force` ignora la pianificazione. Restituisce true se è stato scritto. */
export async function runAutoBackup(force = false): Promise<boolean> {
	loadAutoBackup();
	if (!autoBackup.dir || (!force && autoBackup.mode === 'off')) return false;
	const parts = backupSelection();
	if (!parts.length) return false;
	const now = Date.now();
	if (!force) {
		const last = autoBackup.last ? Date.parse(autoBackup.last) : 0;
		if (now - last < interval(autoBackup.mode)) return false;
	}
	// più finestre aperte: ne basta una (blocco condiviso + piccola attesa casuale)
	const lock = Number(get(K_LOCK) ?? 0);
	if (!force && now - lock < 2 * 60_000) return false;
	if (!force) {
		put(K_LOCK, String(now));
		await new Promise((r) => setTimeout(r, 200 + Math.random() * 600));
		if (Number(get(K_LOCK)) !== now) return false;
	}
	autoBackup.running = true;
	autoBackup.error = '';
	try {
		await autoBackupTo(autoBackup.dir, autoBackup.keep, parts);
		const iso = new Date().toISOString();
		autoBackup.last = iso;
		put(K_LAST, iso);
		return true;
	} catch (e) {
		console.error('backup automatico non riuscito', e);
		autoBackup.error = backupErrorText(e);
		return false;
	} finally {
		autoBackup.running = false;
		put(K_LOCK, '0');
	}
}

/** Controlla all'avvio (dopo qualche secondo) e poi ogni 30 minuti. Restituisce la funzione di arresto. */
export function startAutoBackup(): () => void {
	loadAutoBackup();
	const first = setTimeout(() => void runAutoBackup(), 20_000);
	const iv = setInterval(() => void runAutoBackup(), 30 * 60_000);
	return () => {
		clearTimeout(first);
		clearInterval(iv);
	};
}
