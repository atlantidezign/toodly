<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { onDestroy, tick, untrack } from 'svelte';
	import { Switch } from 'bits-ui';
	import { RefreshCw, QrCode, Trash2, Link, Copy, ScanLine, CircleCheck, TriangleAlert } from '@lucide/svelte';
	import { scan, Format, checkPermissions, requestPermissions } from '@tauri-apps/plugin-barcode-scanner';
	import { t as tt } from '../i18n.svelte';
	import { showToast, askConfirm, ui } from '../nav.svelte';
	import { isMobile } from '../platform';
	import { vaultApi } from '../vault';
	import { syncApi, syncAll, sync, refreshSync, checkLinks, setSyncEvery, LOCAL_NET_DENIED, type SyncStatus, type PairingInfo } from '../sync.svelte';
	import { seenRecently, SYNC_EVERY } from '../syncstatus';
	import Select from './Select.svelte';
	import { ensureLocalNetwork } from '../localnet';

	let { active = false }: { active?: boolean } = $props();
	let st = $state<SyncStatus | null>(null);
	let pairing = $state<PairingInfo | null>(null);
	let left = $state(0);
	let code = $state('');
	let host = $state('');
	let name = $state('');
	let err = $state('');
	let timer: ReturnType<typeof setInterval> | undefined;
	/** esito dell'ultimo abbinamento, mostrato finché le impostazioni restano aperte */
	let done = $state<{ ok: boolean; text: string } | null>(null);
	let clock = $state(Date.now());
	let root = $state<HTMLElement>();
	let pairingSince = 0;

	async function load() {
		st = await refreshSync();
		if (st) name = st.device_name;
	}
	// ogni volta che la finestra delle impostazioni si apre si rilegge lo stato
	$effect(() => {
		if (!active) {
			stopPairing(false);
			done = null;
			return;
		}
		untrack(async () => {
			await load();
			// aperte dall'indicatore: si va direttamente a questa sezione
			if (ui.settingsSection === 'sync') {
				ui.settingsSection = null;
				await tick();
				root?.scrollIntoView({ block: 'start' });
			}
			await checkLinks();
		});
		const every = setInterval(() => (clock = Date.now()), 15_000);
		return () => clearInterval(every);
	});
	// una sincronizzazione automatica avvenuta a impostazioni aperte aggiorna l'ora mostrata
	$effect(() => {
		void sync.lastSync;
		untrack(() => {
			if (active && st) void refreshSync().then((s) => (st = s ?? st));
		});
	});
	const everyOptions = $derived(SYNC_EVERY.map((n) => ({ value: String(n), label: n === 0 ? tt('Disattivata') : n === 1 ? tt('Ogni minuto') : tt('Ogni {n} minuti', { n }) })));
	// un dispositivo si è fatto vivo: si rilegge l'elenco e, se era in corso un abbinamento, lo si dichiara riuscito
	$effect(() => {
		void sync.peerTick;
		untrack(() => {
			if (!active || !sync.peerTick) return;
			clock = Date.now();
			if (pairing && sync.paired && sync.paired.at >= pairingSince) {
				stopPairing(false);
				done = { ok: true, text: tt('«{n}» è collegato. Sul telefono la sincronizzazione parte da sola.', { n: sync.paired.name }) };
			}
			void refreshSync().then((s) => (st = s ?? st));
		});
	});
	onDestroy(() => stopPairing(false));

	async function toggleVault(on: boolean) {
		err = '';
		try {
			await syncApi.setVault(on);
		} catch (e) {
			err = String(e);
		}
		await load();
	}
	function discardVault() {
		askConfirm({
			title: tt('Usare il vault dell\'altro dispositivo'),
			message: tt('Il vault di questo dispositivo verrà eliminato e sostituito da quello dell\'altro, che ti chiederà la sua password master. Esporta o copia prima ciò che ti serve: l\'operazione non si può annullare.'),
			label: tt('Elimina e usa l\'altro'),
			danger: true,
			run: async () => {
				await vaultApi.discard();
				await invoke('news_clear', { kind: 'vault' }).catch(() => {});
				sync.vault = '';
				await syncAll(true);
				await load();
			}
		});
	}
	async function toggleServer(on: boolean) {
		err = '';
		try {
			await syncApi.setServer(on);
			if (!on) stopPairing(false);
		} catch (e) {
			err = String(e);
		}
		await load();
	}

	async function startPairing() {
		err = '';
		done = null;
		pairingSince = Date.now();
		try {
			pairing = await syncApi.pairingStart(host.trim() || undefined);
			left = pairing.expires_in;
			clearInterval(timer);
			timer = setInterval(() => {
				left -= 1;
				if (left <= 0) stopPairing(true);
			}, 1000);
			await load();
		} catch (e) {
			err = String(e);
		}
	}
	function stopPairing(cancelRemote: boolean) {
		clearInterval(timer);
		if (pairing && cancelRemote) void syncApi.pairingCancel();
		pairing = null;
	}

	async function copyCode() {
		if (!pairing) return;
		try {
			await navigator.clipboard.writeText(pairing.payload);
			showToast(tt('Codice copiato'));
		} catch {
			showToast(tt('Copia non riuscita: selezionare il testo a mano'));
		}
	}

	/** Telefono: legge il QR mostrato dal PC con la fotocamera e abbina. */
	async function scanQr() {
		err = '';
		try {
			let p = await checkPermissions();
			if (p !== 'granted') p = await requestPermissions();
			if (p !== 'granted') {
				err = tt('Serve il permesso di usare la fotocamera.');
				return;
			}
			const r = await scan({ windowed: false, formats: [Format.QRCode] });
			code = r.content;
			await pair();
		} catch (e) {
			const m = String(e);
			if (!/cancel/i.test(m)) err = m;
		}
	}

	async function pair() {
		err = '';
		done = null;
		try {
			if (!(await ensureLocalNetwork(true))) {
				err = tt(LOCAL_NET_DENIED);
				return;
			}
			const id = await syncApi.pair(code.trim());
			code = '';
			await load();
			showToast(tt('Abbinato. Sincronizzo…'));
			await syncAll(true);
			await load();
			const n = st?.remotes.find((r) => r.id === id)?.name ?? 'PC';
			done = sync.lastError
				? { ok: false, text: tt('Abbinato a «{n}», ma la prima sincronizzazione non è riuscita. Controlla che toodly sia aperto sul PC e premi «Sincronizza ora».', { n }) }
				: { ok: true, text: tt('Collegato a «{n}»: i dati sono sincronizzati.', { n }) };
		} catch (e) {
			err = String(e);
		}
	}

	async function now() {
		await syncAll(true);
		await load();
	}
	async function saveName() {
		try {
			await syncApi.setName(name);
			await load();
		} catch (e) {
			err = String(e);
		}
	}
	function forgetPeer(id: string, n: string) {
		askConfirm({
			title: tt('Rimuovere il dispositivo'),
			message: tt('Rimuovere «{n}»? Non potrà più sincronizzare con questo dispositivo.', { n }),
			label: tt('Rimuovi'),
			danger: true,
			run: async () => {
				await syncApi.forgetPeer(id);
				await load();
			}
		});
	}
	function forgetRemote(id: string, n: string) {
		askConfirm({
			title: tt('Scollegare il dispositivo'),
			message: tt('Scollegare «{n}»? I dati già sincronizzati restano qui.', { n }),
			label: tt('Scollega'),
			danger: true,
			run: async () => {
				await syncApi.forgetRemote(id);
				await load();
			}
		});
	}
	const fmt = (iso: string | null) => (iso ? new Date(iso).toLocaleString() : tt('mai'));
	function linkText(id: string, last: string | null): string {
		const l = sync.links[id];
		if (l?.state === 'checking') return tt('Verifica del collegamento…');
		if (l?.state === 'ok') return tt('Collegato: il PC risponde');
		if (l?.state === 'error') return l.error.includes('non autorizzato') ? tt('Non più autorizzato: ripeti l\'abbinamento') : tt('Non raggiungibile: PC spento, toodly chiuso o rete diversa');
		return last ? tt('Abbinato') : tt('Abbinato, non ancora sincronizzato');
	}
	function linkDot(id: string): string {
		const s = sync.links[id]?.state;
		return s === 'ok' ? 'bg-emerald-500' : s === 'error' ? 'bg-p3' : 'bg-faint';
	}
</script>

<section class="scroll-mt-2 space-y-3" bind:this={root}>
	<h4 class="mb-2.5 border-b border-border pb-1 text-[11.5px] font-semibold tracking-wider text-accent uppercase">{tt('Sincronizzazione')}</h4>
	<p class="text-[12px] text-muted">
		{isMobile
			? tt('Collega il telefono al PC sulla stessa rete Wi-Fi: i task si sincronizzano nei due sensi. Gli allegati e le preferenze del dispositivo restano locali.')
			: tt('Sincronizza i dati con il telefono (o un altro PC) sulla stessa rete. I dati viaggiano cifrati e solo verso i dispositivi che abbini.')}
	</p>

	{#if st}
		<div class="flex items-center gap-3">
			<label class="flex-1">
				<div class="font-medium">{tt('Nome di questo dispositivo')}</div>
				<input class="field mt-1 w-full" bind:value={name} maxlength="60" onchange={saveName} />
			</label>
		</div>

		<div class="flex items-center gap-3">
			<div class="flex-1">
				<div class="font-medium">{tt('Sincronizza anche il vault password')}</div>
				<div class="text-[12px] text-muted">{tt('Va acceso su entrambi i dispositivi. Viaggiano solo dati cifrati: la password master non lascia mai il dispositivo e va digitata su ciascuno. Un telefono smarrito conserva una copia cifrata del vault, protetta solo dalla password master.')}</div>
			</div>
			<Switch.Root checked={st.vault_sync} onCheckedChange={toggleVault} class="relative h-6 w-10 shrink-0 rounded-full bg-hover transition-colors data-[state=checked]:bg-accent">
				<Switch.Thumb class="block size-5 translate-x-0.5 rounded-full bg-white shadow transition-transform data-[state=checked]:translate-x-[18px]" />
			</Switch.Root>
		</div>
		{#if st.vault_sync && sync.vault === 'remote_off'}
			<p class="text-[12px] text-muted">{tt('Il vault non si sincronizza finché non lo accendi anche sull\'altro dispositivo.')}</p>
		{:else if st.vault_sync && sync.vault === 'conflict'}
			<div class="space-y-2 rounded-lg border border-p3 p-3">
				<p class="text-[12.5px]">{tt('I due dispositivi hanno vault diversi e non si possono fondere. Scegli quale tenere.')}</p>
				<button class="btn" onclick={discardVault}>{tt('Usa il vault dell\'altro dispositivo…')}</button>
			</div>
		{/if}

		{#if !isMobile}
			<div class="flex items-center gap-3">
				<div class="flex-1">
					<div class="font-medium">{tt('Consenti la sincronizzazione')}</div>
					<div class="text-[12px] text-muted">
						{#if st.server_enabled && st.server_port}{tt('In ascolto su {host}:{port}', { host: st.host ?? '?', port: st.server_port })}{:else}{tt('Gli altri dispositivi possono collegarsi a questo PC.')}{/if}
					</div>
				</div>
				<Switch.Root checked={st.server_enabled} onCheckedChange={toggleServer} class="relative h-6 w-10 shrink-0 rounded-full bg-hover transition-colors data-[state=checked]:bg-accent">
					<Switch.Thumb class="block size-5 translate-x-0.5 rounded-full bg-white shadow transition-transform data-[state=checked]:translate-x-[18px]" />
				</Switch.Root>
			</div>

			{#if st.server_enabled}
				{#if pairing}
					<div class="space-y-2 rounded-lg border border-border p-3">
						<div class="mx-auto w-fit rounded bg-white p-1 [&>svg]:block [&>svg]:size-[220px]">{@html pairing.qr_svg}</div>
						<p class="text-center text-[12px] text-muted">{tt('Sul telefono: Impostazioni → Sincronizzazione → Scansiona il QR (o incolla il codice). Valido {s} s, una sola volta.', { s: left })}</p>
						<textarea class="field h-16 w-full font-mono text-[11px]" readonly value={pairing.payload}></textarea>
						<div class="flex gap-2">
							<button class="btn" onclick={copyCode}><Copy size={14} />{tt('Copia il codice')}</button>
							<button class="btn" onclick={() => stopPairing(true)}>{tt('Annulla')}</button>
						</div>
					</div>
				{:else}
					<p class="text-[12px] text-muted">{tt('Per collegare il telefono: premi «Abbina un dispositivo…» (appare il QR), poi sul telefono apri Impostazioni → Sincronizzazione → Scansiona il QR del PC. Telefono e PC devono essere sulla stessa rete Wi-Fi.')}</p>
					<div class="flex items-end gap-2">
						<label class="flex-1">
							<div class="text-[12px] text-muted">{tt('Indirizzo del PC (solo se quello rilevato non funziona)')}</div>
							<input class="field mt-1 w-full" placeholder={st.host ?? '192.168.1.20'} bind:value={host} />
						</label>
						<button class="btn" onclick={startPairing}><QrCode size={14} />{tt('Abbina un dispositivo…')}</button>
					</div>
				{/if}
			{/if}

			{#if st.peers.length}
				<div class="space-y-1">
					<div class="text-[12px] font-medium text-muted">{tt('Dispositivi abbinati')}</div>
					{#each st.peers as p (p.id)}
						{@const recent = seenRecently(p.last_seen, clock)}
						<div class="flex items-center gap-2 rounded-lg bg-hover px-3 py-1.5">
							<span class="size-2.5 shrink-0 rounded-full {recent ? 'bg-emerald-500' : 'bg-faint'}" aria-hidden="true"></span>
							<div class="min-w-0 flex-1">
								<div class="truncate">{p.name}</div>
								<div class="text-[11.5px] text-muted">{recent ? tt('Attivo da poco') : tt('Abbinato')} · {tt('ultimo contatto')}: {fmt(p.last_seen)}</div>
							</div>
							<button class="icon-btn" aria-label={tt('Rimuovi')} onclick={() => forgetPeer(p.id, p.name)}><Trash2 size={14} /></button>
						</div>
					{/each}
					<p class="text-[11.5px] text-muted">{tt('La sincronizzazione parte dal telefono: si fa da lì, con «Sincronizza ora».')}</p>
				</div>
			{/if}
		{/if}

		{#if done}
			<div class="flex items-start gap-2 rounded-lg border px-3 py-2 text-[12.5px] {done.ok ? 'border-emerald-500' : 'border-p2'}" role="status">
				{#if done.ok}<CircleCheck size={16} class="mt-px shrink-0 text-emerald-500" />{:else}<TriangleAlert size={16} class="mt-px shrink-0 text-p2" />{/if}
				<span>{done.text}</span>
			</div>
		{/if}

		<div class="space-y-2">
			<div class="text-[12px] font-medium text-muted">{isMobile ? tt('PC collegato') : tt('Collegato a un altro dispositivo')}</div>
			{#each st.remotes as r (r.id)}
				<div class="flex flex-wrap items-center gap-2 rounded-lg bg-hover px-3 py-1.5">
					<div class="min-w-[8rem] flex-1">
						<div class="truncate">{r.name}</div>
						<div class="flex items-center gap-1.5 text-[12px]"><span class="size-2.5 shrink-0 rounded-full {linkDot(r.id)}" aria-hidden="true"></span>{linkText(r.id, r.last_sync)}</div>
						<div class="text-[11.5px] text-muted">{tt('Ultima sincronizzazione')}: {fmt(r.last_sync)}</div>
					</div>
					<button class="btn {isMobile ? 'btn-primary order-last h-11 w-full justify-center' : ''}" disabled={sync.busy} onclick={now}><RefreshCw size={14} class={sync.busy ? 'animate-spin' : ''} />{tt('Sincronizza ora')}</button>
					<button class="icon-btn" aria-label={tt('Scollega')} onclick={() => forgetRemote(r.id, r.name)}><Trash2 size={14} /></button>
				</div>
			{/each}
			{#if isMobile}
				<div class="flex items-center gap-3 py-1">
					<div class="flex-1">
						<div class="font-medium">{tt('Sincronizzazione automatica')}</div>
						<div class="text-[12px] text-muted">{tt('Mentre toodly è aperto. Si sincronizza comunque all\'avvio e quando torni sull\'app.')}</div>
					</div>
					<Select class="w-40" value={String(sync.every)} options={everyOptions} onchange={(v) => setSyncEvery(Number(v))} />
				</div>
				<button class="btn btn-primary w-full justify-center" onclick={scanQr}><ScanLine size={15} />{tt('Scansiona il QR del PC')}</button>
			{/if}
			<div class="flex items-end gap-2">
				<label class="flex-1">
					<div class="text-[12px] text-muted">{isMobile ? tt('…oppure incolla il codice') : tt('Codice di abbinamento (dal PC)')}</div>
					<input class="field mt-1 w-full font-mono text-[11px]" placeholder="toodly1:…" bind:value={code} />
				</label>
				<button class="btn" disabled={!code.trim()} onclick={pair}><Link size={14} />{tt('Abbina')}</button>
			</div>
		</div>
		{#if err}<p class="text-[12px] text-p3">{err}</p>{/if}
		{#if sync.lastError && !err}<p class="text-[12px] text-p3">{tt('Ultimo tentativo non riuscito')}: {sync.lastError}</p>{/if}
	{/if}
</section>
