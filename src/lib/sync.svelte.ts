/** Sincronizzazione tra dispositivi (docs/DEVELOPER.md §10): ponte verso il motore in Rust e stato per l'interfaccia. */
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { store } from './store.svelte';
import { ui, showToast } from './nav.svelte';
import { t } from './i18n.svelte';
import { isMobile } from './platform';
import { uiprefs, setShowVault } from './uiprefs.svelte';
import { listDatasets, assignDataset, deleteDataset } from './datasets';
import { go } from './nav.svelte';
import { setToOpen, parseEvery, autoDue } from './syncstatus';
import { loadFilePref, saveFilePref } from './filepref';
import { ensureLocalNetwork, holdMulticast } from './localnet';

export interface SyncPeer {
	id: string;
	name: string;
	added: string;
	/** ultima richiesta ricevuta da questo dispositivo */
	last_seen: string | null;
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
	/** task presenti nel set dopo la sincronizzazione */
	tasks: number;
}
export interface VaultSummary {
	/** ok, off, remote_off, empty, conflict, unsupported */
	state: string;
	sent: number;
	received: number;
	applied: number;
}
export interface MemoSummary {
	/** ok, unsupported (l'altro dispositivo non conosce ancora le note) */
	state: string;
	sent: number;
	received: number;
	applied: number;
	conflicts: number;
}
export interface SyncSummary {
	memos: MemoSummary | null;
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
	ping: (remote: string) => invoke<void>('sync_ping', { remote }),
	forgetPeer: (id: string) => invoke<void>('sync_forget_peer', { id }),
	forgetRemote: (id: string) => invoke<void>('sync_forget_remote', { id }),
	setVault: (enabled: boolean) => invoke<void>('sync_set_vault', { enabled }),
	setName: (name: string) => invoke<void>('sync_set_device_name', { name }),
	prepare: (store: string) => invoke<void>('sync_prepare', { store })
};

/** Esito dell'ultimo contatto con un dispositivo abbinato (in questa sessione). */
export interface Link {
	state: 'checking' | 'ok' | 'error';
	error: string;
}

const EVERY_KEY = 'toodly.syncEvery';
function loadEvery(): number {
	try {
		return parseEvery(localStorage.getItem(EVERY_KEY));
	} catch {
		return parseEvery(null);
	}
}
export function setSyncEvery(minutes: number) {
	sync.every = parseEvery(String(minutes));
	try {
		localStorage.setItem(EVERY_KEY, String(sync.every));
	} catch {}
	saveFilePref('sync-every', String(sync.every));
}
/** quando è partito l'ultimo tentativo, manuale o automatico */
let lastAttempt = 0;

export const sync = $state<{
	busy: boolean;
	remotes: number;
	lastError: string;
	vault: string;
	/** per ogni dispositivo a cui ci colleghiamo */
	links: Record<string, Link>;
	/** cambia quando un dispositivo abbinato a noi si fa vivo */
	peerTick: number;
	/** ultimo dispositivo che si è abbinato a noi */
	paired: { name: string; at: number } | null;
	/** dispositivi a cui ci colleghiamo e dispositivi abbinati a noi (per gli indicatori) */
	remoteIds: string[];
	peers: SyncPeer[];
	serverOn: boolean;
	/** ultima sincronizzazione riuscita (tra tutti i dispositivi a cui ci colleghiamo) */
	lastSync: string | null;
	/** sincronizzazione automatica ogni tot minuti (0 = spenta); impostazione di questo dispositivo */
	every: number;
}>({ busy: false, remotes: 0, lastError: '', vault: '', links: {}, peerTick: 0, paired: null, remoteIds: [], peers: [], serverOn: false, lastSync: null, every: loadEvery() });

export async function refreshSync(): Promise<SyncStatus | null> {
	try {
		const s = await syncApi.status();
		sync.remotes = s.remotes.length;
		sync.remoteIds = s.remotes.map((r) => r.id);
		sync.peers = s.peers;
		sync.lastSync = s.remotes.reduce<string | null>((a, r) => (r.last_sync && (!a || r.last_sync > a) ? r.last_sync : a), null);
		sync.serverOn = s.server_enabled;
		return s;
	} catch {
		return null;
	}
}

/** Controlla se i dispositivi abbinati rispondono, senza sincronizzare. */
export async function checkLinks(): Promise<void> {
	const s = await refreshSync();
	if (!s || sync.busy) return;
	holdMulticast(true);
	try {
		await Promise.all(
			s.remotes.map(async (r) => {
				sync.links[r.id] = { state: 'checking', error: '' };
				try {
					await syncApi.ping(r.id);
					sync.links[r.id] = { state: 'ok', error: '' };
				} catch (e) {
					sync.links[r.id] = { state: 'error', error: String(e) };
				}
			})
		);
	} finally {
		holdMulticast(false);
	}
}

let openSet: ((id: string) => Promise<void>) | undefined;

/** Sul telefono: se è aperto il set vuoto del primo avvio, passa a quello arrivato dal PC. */
async function showArrivedData(stores: StoreSummary[]): Promise<string | null> {
	const id = ui.datasetId;
	// un set con dei task non si lascia mai: niente riletture inutili a ogni giro automatico
	if (!isMobile || !openSet || !id || store.tasks.length > 0) return null;
	const sets = await listDatasets();
	const here = sets.find((d) => d.id === id);
	if (!here) return null;
	await store.reload();
	const pick = setToOpen(
		{ id, name: here.name, items: store.tasks.length + store.notes.length + store.filters.length + store.groups.length, lists: store.lists.length },
		stores
	);
	if (!pick) return null;
	await assignDataset(pick.open);
	ui.selectedTaskId = null;
	await openSet(pick.open);
	go({ scope: 'all' });
	if (pick.dropCurrent) await deleteDataset(id).catch((e) => console.error(e));
	return sets.find((d) => d.id === pick.open)?.name ?? stores.find((s) => s.id === pick.open)?.name ?? null;
}

export const LOCAL_NET_DENIED = 'Serve il permesso di accedere alla rete locale: Impostazioni di Android → App → toodly → Autorizzazioni → Dispositivi nelle vicinanze.';

/** Sincronizza con tutti i dispositivi abbinati. `manual`: mostra l'esito; altrimenti tace se va storto (rete assente, PC spento…). */
export async function syncAll(manual: boolean): Promise<void> {
	if (sync.busy) return;
	const s = await refreshSync();
	if (!s || s.remotes.length === 0) return;
	sync.busy = true;
	lastAttempt = Date.now();
	const vaultBefore = sync.vault;
	let current = '';
	holdMulticast(true);
	try {
		if (!(await ensureLocalNetwork(manual))) throw new Error(t(LOCAL_NET_DENIED));
		let applied = 0;
		let conflicts = 0;
		const arrived: StoreSummary[] = [];
		for (const r of s.remotes) {
			current = r.id;
			const sum = await syncApi.now(r.id);
			sync.links[r.id] = { state: 'ok', error: '' };
			arrived.push(...sum.stores);
			applied += sum.stores.reduce((n, x) => n + x.applied + x.deleted, 0);
			applied += sum.memos?.applied ?? 0;
			conflicts += sum.memos?.conflicts ?? 0;
			sync.vault = sum.vault?.state ?? '';
			if (sum.vault?.applied) {
				applied += sum.vault.applied;
				// è arrivato un vault dall'altro dispositivo: lo si rende visibile nel menu
				if (!uiprefs.showVault) setShowVault(true);
			}
		}
		sync.lastError = '';
		const opened = await showArrivedData(arrived).catch((e) => {
			console.error(e);
			return null;
		});
		// l'avviso del conflitto non si ripete a ogni giro automatico
		if (sync.vault === 'conflict' && (manual || vaultBefore !== 'conflict')) showToast(t('Il vault di questo dispositivo è diverso da quello dell\'altro: scegli quale tenere in Impostazioni → Sincronizzazione.'));
		else if (conflicts > 0) showToast(t('Note modificate su due dispositivi: aprile per scegliere quale versione tenere.'));
		else if (opened) showToast(t('Dati arrivati dal PC: ora vedi il set «{n}»', { n: opened }));
		else if (manual) showToast(applied > 0 ? t('Sincronizzato: {n} modifiche ricevute', { n: applied }) : t('Sincronizzato: tutto aggiornato'));
	} catch (e) {
		sync.lastError = String(e);
		if (current) sync.links[current] = { state: 'error', error: String(e) };
		if (manual) showToast(t('Sincronizzazione non riuscita') + ': ' + String(e));
	} finally {
		holdMulticast(false);
		sync.busy = false;
		await refreshSync();
	}
}

let started = false;
/** Da chiamare una volta all'avvio: ricarica la vista quando arrivano dati e, sul telefono, sincronizza da sola. */
export function startSync(open?: (id: string) => Promise<void>): () => void {
	if (started) return () => {};
	started = true;
	openSet = open;
	const chosen = sync.every;
	void loadFilePref('sync-every').then((v) => {
		if (v !== null && sync.every === chosen) sync.every = parseEvery(v);
	});
	let unlisten: (() => void) | undefined;
	let unlistenPeer: (() => void) | undefined;
	listen<{ id: string; name: string; paired: boolean }>('sync-peer', (e) => {
		sync.peerTick++;
		void refreshSync();
		if (e.payload.paired) {
			sync.paired = { name: e.payload.name, at: Date.now() };
			showToast(t('«{n}» si è collegato', { n: e.payload.name }));
		}
	}).then((u) => (unlistenPeer = u));
	listen<string>('sync-applied', (e) => {
		if (e.payload === ui.datasetId) void store.reload();
	}).then((u) => (unlisten = u));
	void refreshSync();

	// sul telefono: all'avvio, al ritorno in primo piano e poi a intervalli finché l'app è in vista
	const auto = () => {
		if (!isMobile || Date.now() - lastAttempt < 30_000) return;
		void syncAll(false);
	};
	const periodic = setInterval(() => {
		if (isMobile && autoDue(Date.now(), lastAttempt, sync.every, document.visibilityState === 'visible')) void syncAll(false);
	}, 15_000);
	const vis = () => document.visibilityState === 'visible' && auto();
	document.addEventListener('visibilitychange', vis);
	const first = setTimeout(auto, 2500);
	return () => {
		started = false;
		unlisten?.();
		unlistenPeer?.();
		clearTimeout(first);
		clearInterval(periodic);
		document.removeEventListener('visibilitychange', vis);
	};
}
