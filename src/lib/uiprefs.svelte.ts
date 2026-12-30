/** Preferenze di interfaccia salvate in localStorage (prefisso `toodly.`: finiscono anche nei backup). */
import { invoke } from '@tauri-apps/api/core';
import { BACKUP_PARTS, parseBackupOff, type BackupPart } from './backupparts';
const KEY_NUMBERS = 'toodly.showNumbers';
const KEY_BADGE = 'toodly.badge';
const KEY_NEWS = 'toodly.news';
const KEY_PROMPT_DONE = 'toodly.promptDone';
const KEY_ECONOMY = 'toodly.showEconomy';
const KEY_ECO_OFF = 'toodly.economyOff';
const KEY_REMINDERS = 'toodly.reminders';
const KEY_ALLDAY = 'toodly.allDayTime';
const KEY_TOUR = 'toodly.tourDone';
const KEY_DENSITY = 'toodly.density';
const KEY_SCALE = 'toodly.textScale';
const KEY_SECTIONS = 'toodly.drawerClosed';
const KEY_VAULT = 'toodly.showVault';
const KEY_VAULT_IDLE = 'toodly.vaultIdle';
const KEY_VAULT_CLIP = 'toodly.vaultClip';
const KEY_BACKUP_OFF = 'toodly.backupOff';
let vaultChanges = 0;

export const uiprefs = $state<{ showBadge: boolean; showNews: boolean; promptDone: boolean; showNumbers: boolean; showEconomy: boolean; showVault: boolean; vaultIdle: number; vaultClip: number; economyOff: string[]; backupOff: BackupPart[]; remindersEnabled: boolean; allDayTime: string; tourDone: boolean; closedSections: string[]; density: 'compact' | 'normal' | 'comfy'; textScale: number }>({
	showBadge: true,
	showNews: true,
	promptDone: false,
	showNumbers: false,
	showEconomy: false,
	showVault: false,
	vaultIdle: 300,
	vaultClip: 30,
	economyOff: [],
	backupOff: [],
	remindersEnabled: true,
	allDayTime: '09:00',
	tourDone: true,
	closedSections: [],
	density: 'normal',
	textScale: 100
});

function get(key: string): string | null {
	try {
		return localStorage.getItem(key);
	} catch {
		return null;
	}
}
function put(key: string, v: string) {
	try {
		localStorage.setItem(key, v);
	} catch {}
}

/** Densità delle righe e dimensione dell'interfaccia (zoom del documento). */
function applyAppearance() {
	const el = document.documentElement;
	el.dataset.density = uiprefs.density;
	el.style.setProperty('zoom', uiprefs.textScale === 100 ? '' : String(uiprefs.textScale / 100));
}

function load() {
	uiprefs.showNumbers = get(KEY_NUMBERS) === '1';
	uiprefs.promptDone = get(KEY_PROMPT_DONE) === '1';
	uiprefs.showBadge = get(KEY_BADGE) !== '0';
	uiprefs.showNews = get(KEY_NEWS) !== '0';
	uiprefs.showEconomy = get(KEY_ECONOMY) === '1';
	uiprefs.showVault = get(KEY_VAULT) === '1';
	const vi = Number(get(KEY_VAULT_IDLE) ?? 300);
	uiprefs.vaultIdle = Number.isFinite(vi) && vi >= 0 ? vi : 300;
	const vc = Number(get(KEY_VAULT_CLIP) ?? 30);
	uiprefs.vaultClip = Number.isFinite(vc) && vc >= 0 ? vc : 30;
	try {
		const off = JSON.parse(get(KEY_ECO_OFF) ?? '[]');
		uiprefs.economyOff = Array.isArray(off) ? off.filter((x) => typeof x === 'string') : [];
	} catch {
		uiprefs.economyOff = [];
	}
	uiprefs.backupOff = parseBackupOff(get(KEY_BACKUP_OFF));
	uiprefs.remindersEnabled = get(KEY_REMINDERS) !== '0';
	const t = get(KEY_ALLDAY);
	uiprefs.allDayTime = t && /^\d{2}:\d{2}$/.test(t) ? t : '09:00';
	uiprefs.tourDone = get(KEY_TOUR) === '1';
	const d = get(KEY_DENSITY);
	uiprefs.density = d === 'compact' || d === 'comfy' ? d : 'normal';
	const sc = Number(get(KEY_SCALE));
	uiprefs.textScale = [90, 100, 110, 125].includes(sc) ? sc : 100;
	applyAppearance();
	try {
		const arr = JSON.parse(get(KEY_SECTIONS) ?? '[]');
		uiprefs.closedSections = Array.isArray(arr) ? arr.filter((x) => typeof x === 'string') : [];
	} catch {
		uiprefs.closedSections = [];
	}
}

export function initUiPrefs() {
	load();
	// le altre finestre condividono localStorage: le preferenze restano sincronizzate
	window.addEventListener('storage', (e) => {
		if (e.key && e.key.startsWith('toodly.')) load();
	});
}

/**
 * All'avvio: la scelta salvata su file prevale sul localStorage. Se non c'è ancora, si migra quella
 * del localStorage; se manca anche quella ma un vault esiste già, lo si mostra.
 */
export async function restoreVaultVisibility(vaultExists: () => Promise<boolean>) {
	const before = vaultChanges;
	const saved = await invoke<boolean | null>('get_vault_visible').catch(() => null);
	let v: boolean | null = typeof saved === 'boolean' ? saved : null;
	if (v === null) {
		const local = get(KEY_VAULT);
		if (local !== null) v = local === '1';
		else if (await vaultExists().catch(() => false)) v = true;
	}
	// se nel frattempo l'interruttore è stato usato, vale la scelta appena fatta
	if (v !== null && before === vaultChanges) setShowVault(v);
}

/** Cerchietto con i task scaduti o di oggi sull'icona nella barra delle applicazioni. */
export function setShowBadge(v: boolean) {
	uiprefs.showBadge = v;
	put(KEY_BADGE, v ? '1' : '0');
}
/** Avviso e numero sulle icone per ciò che arriva con la sincronizzazione. */
export function setShowNews(v: boolean) {
	uiprefs.showNews = v;
	put(KEY_NEWS, v ? '1' : '0');
}
/** «Crea prompt»: include anche le sotto-attività completate (segnate con una casella spuntata). */
export function setPromptDone(v: boolean) {
	uiprefs.promptDone = v;
	put(KEY_PROMPT_DONE, v ? '1' : '0');
}
export function setShowNumbers(v: boolean) {
	uiprefs.showNumbers = v;
	put(KEY_NUMBERS, v ? '1' : '0');
}
export function setShowEconomy(v: boolean) {
	uiprefs.showEconomy = v;
	put(KEY_ECONOMY, v ? '1' : '0');
}
export function setShowVault(v: boolean) {
	vaultChanges++;
	uiprefs.showVault = v;
	put(KEY_VAULT, v ? '1' : '0');
	invoke('set_vault_visible', { visible: v }).catch((e) => console.error(e));
}
export function setVaultIdle(v: number) {
	uiprefs.vaultIdle = v;
	put(KEY_VAULT_IDLE, String(v));
}
export function setVaultClip(v: number) {
	uiprefs.vaultClip = v;
	put(KEY_VAULT_CLIP, String(v));
}
/** Mostra o nasconde gli importi in una vista (o superficie) quando «Economia» è attiva. */
export function setEconomyIn(view: string, on: boolean) {
	uiprefs.economyOff = on ? uiprefs.economyOff.filter((v) => v !== view) : [...new Set([...uiprefs.economyOff, view])];
	put(KEY_ECO_OFF, JSON.stringify(uiprefs.economyOff));
}
/** Parti incluse nel backup dei selezionati e in quello automatico (si salvano quelle escluse: di base c'è tutto). */
export function setBackupPart(part: BackupPart, on: boolean) {
	uiprefs.backupOff = BACKUP_PARTS.filter((p) => (p === part ? !on : uiprefs.backupOff.includes(p)));
	put(KEY_BACKUP_OFF, JSON.stringify(uiprefs.backupOff));
}
export const backupSelection = (): BackupPart[] => BACKUP_PARTS.filter((p) => !uiprefs.backupOff.includes(p));
export function setRemindersEnabled(v: boolean) {
	uiprefs.remindersEnabled = v;
	put(KEY_REMINDERS, v ? '1' : '0');
}
export function setAllDayTime(v: string) {
	if (!/^\d{2}:\d{2}$/.test(v)) return;
	uiprefs.allDayTime = v;
	put(KEY_ALLDAY, v);
}
export function setTourDone(v: boolean) {
	uiprefs.tourDone = v;
	put(KEY_TOUR, v ? '1' : '0');
}
export function toggleSection(key: string) {
	uiprefs.closedSections = uiprefs.closedSections.includes(key)
		? uiprefs.closedSections.filter((k) => k !== key)
		: [...uiprefs.closedSections, key];
	put(KEY_SECTIONS, JSON.stringify(uiprefs.closedSections));
}
export function setDensity(v: 'compact' | 'normal' | 'comfy') {
	uiprefs.density = v;
	put(KEY_DENSITY, v);
	applyAppearance();
}
export function setTextScale(v: number) {
	uiprefs.textScale = v;
	put(KEY_SCALE, String(v));
	applyAppearance();
}
