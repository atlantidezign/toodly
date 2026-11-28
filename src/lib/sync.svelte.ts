/** Sincronizzazione tra dispositivi (docs/DEVELOPER.md §10): ponte verso il motore in Rust e stato per l'interfaccia. */
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { store } from './store.svelte';
import { ui, showToast } from './nav.svelte';
import { t } from './i18n.svelte';
import { isMobile } from './platform';
import { uiprefs, setShowVault } from './uiprefs.svelte';

export interface SyncPeer {
	id: string;
	name: string;
	added: string;
}
export interface SyncRemote {
	id: string;
	name: string;
	hosts: string[];
	port: number;
	last_sync: string | null;
}
export interface SyncStatus {
	device_id: string;
	device_name: string;
	server_enabled: boolean;
	server_port: number | null;
	host: string | null;
	peers: SyncPeer[];
	remotes: SyncRemote[];
	vault_sync: boolean;
}
export interface PairingInfo {
	payload: string;
	qr_svg: string;
	hosts: string[];
	port: number;
	fingerprint: string;
	expires_in: number;
}
export interface StoreSummary {
	id: string;
	name: string;
	sent: number;
	received: number;
	applied: number;
	deleted: number;
}
export interface VaultSummary {
	/** ok, off, remote_off, empty, conflict, unsupported */
	state: string;
	sent: number;
	received: number;
	applied: number;
}
export interface SyncSummary {
	vault: VaultSummary | null;
	stores: StoreSummary[];
	at: string;
}

export const syncApi = {
	status: () => invoke<SyncStatus>('sync_status'),
	setServer: (enabled: boolean) => invoke<void>('sync_set_server', { enabled }),
	pairingStart: (host?: string) => invoke<PairingInfo>('sync_pairing_start', { host: host ?? null }),
	pairingCancel: () => invoke<void>('sync_pairing_cancel'),
	pair: (payload: string) => invoke<string>('sync_pair', { payload }),
	now: (remote: string) => invoke<SyncSummary>('sync_now', { remote }),
	forgetPeer: (id: string) => invoke<void>('sync_forget_peer', { id }),
	forgetRemote: (id: string) => invoke<void>('sync_forget_remote', { id }),
	setVault: (enabled: boolean) => invoke<void>('sync_set_vault', { enabled }),
	setName: (name: string) => invoke<void>('sync_set_device_name', { name }),
	prepare: (store: string) => invoke<void>('sync_prepare', { store })
};

export const sync = $state<{ busy: boolean; remotes: number; lastError: string; vault: string }>({ busy: false, remotes: 0, lastError: '', vault: '' });

export async function refreshSync(): Promise<SyncStatus | null> {
	try {
		const s = await syncApi.status();
		sync.remotes = s.remotes.length;
		return s;
	} catch {
		return null;
	}
}

/** Sincronizza con tutti i dispositivi abbinati. `manual`: mostra l'esito; altrimenti tace se va storto (rete assente, PC spento…). */
export async function syncAll(manual: boolean): Promise<void> {
	if (sync.busy) return;
	const s = await refreshSync();
	if (!s || s.remotes.length === 0) return;
	sync.busy = true;
	try {
		let applied = 0;
		for (const r of s.remotes) {
			const sum = await syncApi.now(r.id);
			applied += sum.stores.reduce((n, x) => n + x.applied + x.deleted, 0);
			sync.vault = sum.vault?.state ?? '';
			if (sum.vault?.applied) {
				applied += sum.vault.applied;
				// è arrivato un vault dall'altro dispositivo: lo si rende visibile nel menu
				if (!uiprefs.showVault) setShowVault(true);
			}
		}
		sync.lastError = '';
		if (sync.vault === 'conflict') showToast(t('Il vault di questo dispositivo è diverso da quello dell\'altro: scegli quale tenere in Impostazioni → Sincronizzazione.'));
		else if (manual) showToast(applied > 0 ? t('Sincronizzato: {n} modifiche ricevute', { n: applied }) : t('Sincronizzato: tutto aggiornato'));
	} catch (e) {
		sync.lastError = String(e);
		if (manual) showToast(t('Sincronizzazione non riuscita') + ': ' + String(e));
	} finally {
		sync.busy = false;
	}
}

let started = false;
/** Da chiamare una volta all'avvio: ricarica la vista quando arrivano dati e, sul telefono, sincronizza da sola. */
export function startSync(): () => void {
	if (started) return () => {};
	started = true;
	let unlisten: (() => void) | undefined;
	listen<string>('sync-applied', (e) => {
		if (e.payload === ui.datasetId) void store.reload();
	}).then((u) => (unlisten = u));
	void refreshSync();

	let last = 0;
	const auto = () => {
		if (!isMobile || Date.now() - last < 30_000) return;
		last = Date.now();
		void syncAll(false);
	};
	const vis = () => document.visibilityState === 'visible' && auto();
	document.addEventListener('visibilitychange', vis);
	const first = setTimeout(auto, 2500);
	return () => {
		started = false;
		unlisten?.();
		clearTimeout(first);
		document.removeEventListener('visibilitychange', vis);
	};
}
