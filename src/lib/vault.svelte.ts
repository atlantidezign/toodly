/** Stato del vault lato interfaccia: stato di blocco ed elenco (solo intestazioni, mai segreti). */
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { vaultApi, vaultErrorKey, type VaultAuditFinding, type VaultHeader, type VaultStatus } from './vault';
import { oldBefore } from './vaultview';
import { vaultPrefs } from './vaultprefs.svelte';
import { uiprefs } from './uiprefs.svelte';
import { showToast } from './nav.svelte';
import { t } from './i18n.svelte';
import { isMobile } from './platform';

export const vault = $state<{ status: VaultStatus | null; headers: VaultHeader[]; audit: VaultAuditFinding[]; loading: boolean; /** voce da aprire appena la vista del vault è sbloccata */ openId: string | null }>({
	status: null,
	headers: [],
	audit: [],
	loading: false,
	openId: null
});

/** Messaggio leggibile per un errore del backend. */
export function vaultErrorText(e: unknown): string {
	const k = vaultErrorKey(e);
	const base = t(k.key, { n: k.n ?? 0 });
	return k.msg ? `${base}: ${k.msg}` : base;
}
export function toastVaultError(e: unknown) {
	console.error('vault', e);
	showToast(vaultErrorText(e));
}

export async function refreshStatus() {
	try {
		vault.status = await vaultApi.status();
		if (!vault.status.unlocked) {
			vault.headers = [];
			vault.audit = [];
		}
	} catch (e) {
		console.error(e);
	}
}

export async function reloadHeaders() {
	vault.loading = true;
	try {
		vault.headers = await vaultApi.list();
		void reloadAudit();
	} catch (e) {
		// bloccato nel frattempo (timeout o altra finestra): si torna alla schermata di sblocco
		vault.headers = [];
		vault.audit = [];
		await refreshStatus();
		if (vault.status?.unlocked) toastVaultError(e);
	} finally {
		vault.loading = false;
	}
}

/** Controllo delle password: arriva dopo l'elenco, e se fallisce l'elenco resta usabile. */
let auditRun = 0;
export async function reloadAudit() {
	const run = ++auditRun;
	try {
		const found = await vaultApi.audit(oldBefore(vaultPrefs.oldAfter, new Date()));
		if (run === auditRun && vault.headers.length) vault.audit = found;
	} catch (e) {
		if (run === auditRun) vault.audit = [];
		console.error(e);
	}
}

/** Invia al backend i timeout scelti nelle impostazioni. */
export async function pushConfig() {
	try {
		await vaultApi.configure(uiprefs.vaultIdle, uiprefs.vaultClip);
		await refreshStatus();
	} catch (e) {
		console.error(e);
	}
}

/** Il tasto Indietro del telefono chiede alla vista del vault di chiudere il dettaglio aperto (true = fatto). */
export const vaultNav: { close: (() => boolean) | null } = { close: null };

/** Telefono: tornando nell'app dopo più di tanto in background il vault va rinserito con la password. */
const BACKGROUND_GRACE_MS = 30_000;

let stop: UnlistenFn | null = null;
let lastTouch = 0;
const onActivity = () => {
	const now = Date.now();
	if (now - lastTouch < 4000 || !vault.status?.unlocked) return;
	lastTouch = now;
	vaultApi.touch().catch(() => {});
};

/** Avvia l'ascolto del blocco automatico e dell'attività dell'utente. Restituisce la funzione per fermarlo. */
export async function startVault(): Promise<() => void> {
	await pushConfig();
	await refreshStatus();
	if (vault.status?.unlocked) await reloadHeaders();
	let un: UnlistenFn | null = null;
	try {
		un = await listen('vault-locked', () => {
			vault.headers = [];
			vault.audit = [];
			if (vault.status) vault.status.unlocked = false;
			refreshStatus();
		});
	} catch (e) {
		console.error(e);
	}
	let un2: UnlistenFn | null = null;
	try {
		// una sincronizzazione ha cambiato il vault: si ricarica l'elenco (se è cambiata la password, è arrivato prima il blocco)
		un2 = await listen('vault-synced', async () => {
			await refreshStatus();
			if (vault.status?.unlocked) await reloadHeaders();
		});
	} catch (e) {
		console.error(e);
	}
	let hiddenAt = 0;
	const onVis = () => {
		if (!isMobile) return;
		if (document.visibilityState === 'hidden') hiddenAt = Date.now();
		else if (hiddenAt && Date.now() - hiddenAt > BACKGROUND_GRACE_MS && vault.status?.unlocked) {
			void vaultApi.lock().then(refreshStatus).catch(() => {});
		}
	};
	document.addEventListener('visibilitychange', onVis);
	stop = () => {
		un?.();
		un2?.();
		document.removeEventListener('visibilitychange', onVis);
	};
	for (const ev of ['pointerdown', 'keydown', 'wheel'] as const) window.addEventListener(ev, onActivity, { passive: true });
	return () => {
		stop?.();
		stop = null;
		for (const ev of ['pointerdown', 'keydown', 'wheel'] as const) window.removeEventListener(ev, onActivity);
	};
}
