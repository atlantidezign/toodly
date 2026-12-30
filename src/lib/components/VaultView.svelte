<script lang="ts">
	import { untrack, onMount } from 'svelte';
	import { Lock, LockOpen, Plus, FolderPlus, Search, ChevronRight, ChevronDown, ChevronsDownUp, ChevronsUpDown, Folder, Star, KeyRound, ShieldCheck, TriangleAlert, Copy, Eye, EyeOff, Pencil, Trash2, X, Check, FileDown, ExternalLink, UserRound, Repeat, ShieldAlert, Puzzle, ArrowUp, ArrowDown, History, Dices } from '@lucide/svelte';
	import { t, i18n } from '../i18n.svelte';
	import Select from './Select.svelte';
	import { askConfirm, showToast } from '../nav.svelte';
	import { formatStamp, formatDayShort, formatStampDay } from '../dates';
	import { vaultApi, strength, daysToExpiry, vaultErrorKey, type VaultHeader, type VaultItem, type VaultAuditFinding, type EntryPayload, type CopyField } from '../vault';
	import { vault, vaultNav, refreshStatus, reloadHeaders, reloadAudit, toastVaultError, vaultErrorText } from '../vault.svelte';
	import { isMobile, setSecureScreen } from '../platform';
	import { isNews, seenVault } from '../news.svelte';
	import { vaultIcon } from '../vaulticons';
	import { shortUrl, sortEntries, issuesOf, isIgnored, OLD_CHOICES, type VaultIssue, type VaultSortKey } from '../vaultview';
	import { vaultPrefs, setClosed, toggleClosed, sortBy, ignoreFinding, restoreFinding, setOldAfter } from '../vaultprefs.svelte';
	import VaultEntryEditor from './VaultEntryEditor.svelte';
	import VaultGroupEditor from './VaultGroupEditor.svelte';
	import VaultSecurity from './VaultSecurity.svelte';
	import VaultTransfer from './VaultTransfer.svelte';

	const status = $derived(vault.status);
	const unlocked = $derived(!!status?.unlocked);

	// ---------- schermata di creazione / sblocco ----------
	let pw = $state('');
	let pw2 = $state('');
	/** la frase proposta si legge in chiaro: va annotata e ripetuta */
	let showPhrase = $state(false);
	let recoveryKey = $state('');
	let useRecovery = $state(false);
	let withRecovery = $state(true);
	let busy = $state(false);
	let error = $state('');
	let newRecovery = $state<string | null>(null);
	let recoveryAck = $state(false);

	const minLen = $derived(status?.min_password_len ?? 12);
	const pwStrength = $derived(strength(pw));
	const createOk = $derived(pw.length > 0 && pw === pw2);

	async function suggestPhrase() {
		try {
			pw = await vaultApi.passphrase({ lang: i18n.lang });
			pw2 = '';
			showPhrase = true;
		} catch (e) {
			error = vaultErrorText(e);
		}
	}
	function resetForm() {
		showPhrase = false;
		pw = '';
		pw2 = '';
		recoveryKey = '';
		error = '';
	}
	/** Sotto la lunghezza consigliata la password si usa solo dopo una conferma esplicita. */
	function create() {
		if (busy || !createOk) return;
		if (pw.length >= minLen) return void doCreate(false);
		askConfirm({
			title: t('Password non sicura'),
			message: t('Questa password ha meno di {n} caratteri ed è facile da indovinare: chi ottiene il file del vault potrebbe aprirlo. Vuoi usarla comunque?', { n: minLen }),
			label: t('Usa comunque'),
			danger: true,
			run: () => doCreate(true)
		});
	}
	async function doCreate(allowWeak: boolean) {
		if (busy) return;
		busy = true;
		error = '';
		try {
			const r = await vaultApi.create(pw, withRecovery, allowWeak);
			resetForm();
			if (r.recovery) {
				newRecovery = r.recovery;
				recoveryAck = false;
			}
			await refreshStatus();
			await reloadHeaders();
		} catch (e) {
			if (vaultErrorKey(e).key === 'Questa password è tra le più comuni') {
				askConfirm({
					title: t('Password non sicura'),
					message: t('Questa password è tra le più usate, o è fatta allo stesso modo: è tra le prime che si provano. Vuoi usarla comunque?'),
					label: t('Usa comunque'),
					danger: true,
					run: () => doCreate(true)
				});
			} else error = vaultErrorText(e);
		} finally {
			busy = false;
		}
	}
	async function unlock() {
		if (busy) return;
		busy = true;
		error = '';
		try {
			if (useRecovery) await vaultApi.unlockRecovery(recoveryKey.trim());
			else await vaultApi.unlock(pw);
			resetForm();
			await refreshStatus();
			await reloadHeaders();
		} catch (e) {
			const k = vaultErrorKey(e);
			error = k.key === 'Password errata' && useRecovery ? t('Chiave di recupero errata') : vaultErrorText(e);
			pw = '';
		} finally {
			busy = false;
		}
	}
	async function lockNow() {
		selectedId = null;
		await vaultApi.lock().catch(() => {});
		await refreshStatus();
	}

	// ---------- elenco ----------
	let query = $state('');
	let auditOnly = $state(false);
	/** Chiave della sezione Preferiti tra quelle comprimibili (non può coincidere con l'id di un gruppo). */
	const FAVORITES = ':favorites';
	let selectedId = $state<string | null>(null);

	// telefono: niente screenshot né anteprima tra le app recenti; Indietro chiude prima il dettaglio
	onMount(() => {
		if (!isMobile) return;
		setSecureScreen(true);
		vaultNav.close = () => {
			if (!selectedId) return false;
			selectedId = null;
			return true;
		};
		return () => {
			setSecureScreen(false);
			vaultNav.close = null;
		};
	});
	let editor = $state<{ id: string | null; group: string | null } | null>(null);
	let groupEditor = $state<{ id: string | null; parent: string | null } | null>(null);
	let securityOpen = $state(false);
	let transferOpen = $state(false);

	const groups = $derived(vault.headers.filter((h) => h.kind === 'group'));
	const entries = $derived(vault.headers.filter((h) => h.kind === 'entry'));
	const byId = $derived(new Map(vault.headers.map((h) => [h.id, h])));
	const groupIds = $derived(new Set(groups.map((g) => g.id)));
	const q = $derived(query.trim().toLocaleLowerCase());
	const found = $derived(q ? sorted(entries.filter((e) => (e.title + ' ' + e.username + ' ' + e.url).toLocaleLowerCase().includes(q))) : []);
	const favorites = $derived(sorted(entries.filter((e) => e.favorite)));

	function sorted(list: VaultHeader[]): VaultHeader[] {
		return sortEntries(list, vaultPrefs.sort, groupPath);
	}

	// ---------- segnalazioni sulle password ----------
	const ISSUES: Record<VaultIssue, { icon: typeof Repeat; color: string; label: string }> = {
		reused: { icon: Repeat, color: 'text-p3', label: 'Riusata' },
		weak: { icon: ShieldAlert, color: 'text-orange-500', label: 'Debole' },
		pattern: { icon: Puzzle, color: 'text-p1', label: 'Prevedibile' },
		old: { icon: History, color: 'text-muted', label: 'Vecchia' }
	};
	const findings = $derived(new Map(vault.audit.filter((f) => byId.has(f.id)).map((f) => [f.id, f])));
	const active = $derived(new Map([...findings].filter(([id, f]) => !isIgnored(f, vaultPrefs.ignored[id]))));
	const ignoredCount = $derived(findings.size - active.size);
	const flagged = $derived(sorted(entries.filter((e) => active.has(e.id))));
	const ignoredList = $derived(sorted(entries.filter((e) => findings.has(e.id) && !active.has(e.id))));
	const issueCount = (k: VaultIssue) => [...active.values()].filter((f) => issuesOf(f).includes(k)).length;
	function issueText(k: VaultIssue, f: VaultAuditFinding): string {
		if (k === 'reused') return t('La stessa password è usata anche altrove.');
		if (k === 'weak') return t('Corta o facile da indovinare.');
		if (k === 'old') return t('Non la cambi dal {d}.', { d: formatStampDay(f.since) });
		if (f.site && f.similar.length) return t('Contiene il nome del sito ed è costruita come altre password.');
		if (f.site) return t('Contiene il nome del sito o della voce.');
		return t('È costruita come altre password.');
	}
	function related(k: VaultIssue, f: VaultAuditFinding): VaultHeader[] {
		const ids = k === 'reused' ? f.reused : k === 'pattern' ? f.similar : [];
		return ids.map((id) => byId.get(id)).filter((h): h is VaultHeader => !!h);
	}

	/** Figli di un gruppo (o della radice con null): gruppi prima, poi voci; un riferimento a un gruppo mancante va in radice. */
	function childGroups(parent: string | null): VaultHeader[] {
		return groups
			.filter((g) => (g.parent_id && groupIds.has(g.parent_id) ? g.parent_id : null) === parent)
			.sort((a, b) => a.title.localeCompare(b.title));
	}
	function childEntries(parent: string | null): VaultHeader[] {
		return sorted(entries.filter((e) => (e.parent_id && groupIds.has(e.parent_id) ? e.parent_id : null) === parent));
	}
	function countIn(id: string): number {
		return childEntries(id).length + childGroups(id).reduce((n, g) => n + countIn(g.id), 0);
	}
	function groupPath(id: string | null): string {
		const parts: string[] = [];
		let cur = id ? byId.get(id) : undefined;
		for (let i = 0; cur && i < 20; i++) {
			parts.unshift(cur.title);
			cur = cur.parent_id ? byId.get(cur.parent_id) : undefined;
		}
		return parts.join(' / ');
	}
	function collapseAll() {
		setClosed([FAVORITES, ...groups.map((g) => g.id)]);
	}
	function expandAll() {
		setClosed([]);
	}
	function expiryClass(exp: string | null): string {
		const d = daysToExpiry(exp);
		if (d === null) return '';
		return d < 0 ? 'bg-p3/15 text-p3' : d <= 14 ? 'bg-p2/20 text-p2' : '';
	}
	function expiryText(exp: string | null): string {
		const d = daysToExpiry(exp);
		if (d === null) return '';
		if (d < 0) return t('Scaduta');
		if (d === 0) return t('Scade oggi');
		return t('Scade tra {n} g', { n: d });
	}

	// ---------- dettaglio ----------
	let item = $state<VaultItem | null>(null);
	let reveal = $state(false);
	let code = $state<{ code: string; left: number; period: number } | null>(null);

	async function loadItem(id: string) {
		try {
			const it = await vaultApi.get(id);
			if (selectedId === id) item = it;
		} catch (e) {
			item = null;
			selectedId = null;
			await refreshStatus();
			if (vault.status?.unlocked) toastVaultError(e);
		}
	}
	$effect(() => {
		const id = selectedId;
		untrack(() => {
			reveal = false;
			code = null;
			item = null;
		});
		if (id) untrack(() => loadItem(id));
	});
	// aperta dall'elenco delle novità
	$effect(() => {
		const id = vault.openId;
		if (!id || !unlocked || !byId.has(id)) return;
		vault.openId = null;
		selectedId = id;
	});
	$effect(() => {
		if (selectedId && isNews('vault', selectedId)) seenVault([selectedId]);
	});
	// se l'elemento selezionato sparisce (bloccato, eliminato altrove) si chiude il dettaglio
	$effect(() => {
		if (!unlocked) {
			selectedId = null;
			editor = null;
			groupEditor = null;
			securityOpen = false;
			transferOpen = false;
		}
	});

	const entry = $derived(item && item.kind === 'entry' ? (item as EntryPayload & { id: string; created_at: string; updated_at: string }) : null);

	const finding = $derived(entry ? findings.get(entry.id) : undefined);

	// codice TOTP con conto alla rovescia: si richiede al backend a ogni scadenza del periodo
	$effect(() => {
		const e = entry;
		if (!e || !e.totp) return;
		const id = e.id;
		const period = e.totp.period || 30;
		let alive = true;
		let tick: ReturnType<typeof setInterval> | undefined;
		async function fetchCode() {
			try {
				const r = await vaultApi.totp(id);
				if (alive) code = { code: r.code, left: r.seconds_left, period };
			} catch (err) {
				if (alive) code = null;
				console.error(err);
			}
		}
		fetchCode();
		tick = setInterval(() => {
			if (!code) return;
			if (code.left <= 1) fetchCode();
			else code = { ...code, left: code.left - 1 };
		}, 1000);
		return () => {
			alive = false;
			clearInterval(tick);
		};
	});

	async function copy(field: CopyField, id: string | null = selectedId) {
		if (!id) return;
		try {
			await vaultApi.copy(id, field);
			const s = vault.status?.clipboard_secs ?? 0;
			showToast(s > 0 && field !== 'url' ? t('Copiato: la clipboard si svuota tra {n} s', { n: s }) : t('Copiato'));
		} catch (e) {
			toastVaultError(e);
		}
	}
	async function openUrl(id: string | null = selectedId) {
		if (!id) return;
		try {
			await vaultApi.openUrl(id);
		} catch (e) {
			toastVaultError(e);
		}
	}
	function remove(h: { id: string; title: string; kind: string }) {
		askConfirm({
			title: h.kind === 'group' ? t('Elimina gruppo') : t('Elimina voce'),
			message:
				h.kind === 'group'
					? t('Eliminare il gruppo «{name}»? Le voci e i sottogruppi non vengono eliminati: salgono al livello superiore.', { name: h.title })
					: t('Eliminare «{name}» dal vault? L\'operazione non si può annullare.', { name: h.title }),
			label: t('Elimina'),
			danger: true,
			run: async () => {
				try {
					await vaultApi.remove(h.id);
					if (selectedId === h.id) selectedId = null;
					await reloadHeaders();
				} catch (e) {
					toastVaultError(e);
				}
			}
		});
	}
	async function toggleFav() {
		if (!entry) return;
		const { id, created_at, updated_at, ...payload } = entry;
		void created_at;
		void updated_at;
		try {
			await vaultApi.save(id, { ...payload, favorite: !entry.favorite });
			await reloadHeaders();
			await loadItem(id);
		} catch (e) {
			toastVaultError(e);
		}
	}
	function onSaved(id: string) {
		editor = null;
		reloadHeaders();
		selectedId = id;
		if (id === selectedId) loadItem(id);
	}
	// elenco su desktop: una riga per voce, colonne in proporzione e uguali per tutte (il rientro sta dentro la prima)
	const hasBadges = $derived(entries.some((e) => expiryClass(e.expires_at)));
	const columns = $derived('minmax(0,27fr) minmax(0,23fr) minmax(0,24fr) 5.25rem 6.5rem' + (hasBadges ? ' 7.5rem' : '') + ' minmax(0,16fr)');
	function maskDots(n: number) {
		return '•'.repeat(Math.min(Math.max(n, 8), 20));
	}
	const strengthColors = ['bg-hover', 'bg-p3', 'bg-p2', 'bg-p1', 'bg-accent'];
	const strengthLabels = ['', 'Debole', 'Discreta', 'Buona', 'Ottima'];
</script>

{#snippet strengthBar(n: number)}
	<div class="mt-1.5 flex items-center gap-2">
		<div class="flex flex-1 gap-1">
			{#each [1, 2, 3, 4] as i}<span class="h-1 flex-1 rounded-full {n >= i ? strengthColors[n] : 'bg-hover'}"></span>{/each}
		</div>
		<span class="w-14 text-right text-[11px] text-muted">{n ? t(strengthLabels[n]) : ''}</span>
	</div>
{/snippet}

{#snippet entryIcon(e: VaultHeader, box: string, size: number)}
	{@const Icon = vaultIcon(e.icon?.name)}
	<span class="grid {box} shrink-0 place-items-center rounded-md" style="background:color-mix(in srgb, {e.icon?.color || 'var(--accent)'} 18%, transparent); color:{e.icon?.color || 'var(--accent)'}"><Icon {size} /></span>
{/snippet}

{#snippet expiryBadge(e: VaultHeader)}
	{#if expiryClass(e.expires_at)}<span class="shrink-0 rounded-full px-2 py-0.5 text-[11px] font-medium {expiryClass(e.expires_at)}">{expiryText(e.expires_at)}</span>{/if}
{/snippet}

{#snippet flags(id: string)}
	{@const f = active.get(id)}
	{#if f}
		<span class="flex shrink-0 items-center gap-1">
			{#each issuesOf(f) as k (k)}
				{@const I = ISSUES[k].icon}
				<span class={ISSUES[k].color} title={t(ISSUES[k].label) + ': ' + issueText(k, f)} role="img" aria-label={t(ISSUES[k].label)}><I size={13} /></span>
			{/each}
		</span>
	{/if}
{/snippet}

{#snippet quick(label: string, Icon: typeof Copy, run: () => void, disabled: boolean)}
	<button
		class="icon-btn size-7"
		title={label}
		aria-label={label}
		{disabled}
		onclick={(ev) => {
			ev.stopPropagation();
			run();
		}}><Icon size={14} /></button>
{/snippet}

{#snippet sortHead(key: VaultSortKey, label: string, cls: string, pad?: string)}
	<button class="flex min-w-0 items-center gap-1 hover:text-fg {cls} {vaultPrefs.sort.key === key ? 'text-fg' : ''}" style={pad} title={t('Ordina per questa colonna')} onclick={() => sortBy(key)}>
		<span class="truncate">{label}</span>
		{#if vaultPrefs.sort.key === key}{#if vaultPrefs.sort.dir === 1}<ArrowUp size={11} class="shrink-0" />{:else}<ArrowDown size={11} class="shrink-0" />{/if}{/if}
	</button>
{/snippet}

{#snippet columnHeads()}
	<div class="sticky top-0 z-10 mb-1 grid h-8 items-center gap-3 border-b border-border bg-bg pr-3 text-[11px] font-semibold tracking-wider text-faint uppercase" style="grid-template-columns:{columns}">
		{@render sortHead('title', t('Titolo'), '', 'padding-left:10px')}
		{@render sortHead('username', t('Nome utente'), '')}
		{@render sortHead('url', t('URL'), '')}
		<span></span>
		{@render sortHead('updated', t('Modificata'), '')}
		{#if hasBadges}<span></span>{/if}
		{@render sortHead('group', t('Gruppo'), 'justify-end')}
	</div>
{/snippet}

{#snippet newsDot(id: string)}
	{#if isNews('vault', id)}<span class="size-2 shrink-0 rounded-full bg-accent" role="img" title={t('Novità dalla sincronizzazione')} aria-label={t('Novità dalla sincronizzazione')}></span>{/if}
{/snippet}

{#snippet entryRow(e: VaultHeader, depth: number, showPath: boolean)}
	{#if isMobile}
		<button
			class="flex h-11 w-full items-center gap-3 rounded-lg pr-3 text-left transition-colors {selectedId === e.id ? 'bg-active' : 'hover:bg-hover'}"
			style="padding-left:{10 + depth * 18}px"
			onclick={() => (selectedId = e.id)}
		>
			{@render entryIcon(e, 'size-7', 15)}
			<span class="min-w-0 flex-1">
				<span class="flex items-center gap-1.5 truncate font-medium">{@render newsDot(e.id)}{e.title}{#if e.favorite}<Star size={11} class="shrink-0 fill-current text-p2" />{/if}{@render flags(e.id)}</span>
				<span class="block truncate text-[12px] text-muted">{e.username}{#if showPath && e.parent_id}{e.username ? ' · ' : ''}{groupPath(e.parent_id)}{/if}</span>
			</span>
			{@render expiryBadge(e)}
		</button>
	{:else}
		{@const path = showPath && e.parent_id ? groupPath(e.parent_id) : ''}
		<!-- la riga contiene i pulsanti di copia rapida, quindi non può essere essa stessa un <button> -->
		<div
			class="group/row grid h-9 w-full cursor-pointer items-center gap-3 rounded-lg pr-3 text-left transition-colors {selectedId === e.id ? 'bg-active' : 'hover:bg-hover'}"
			style="grid-template-columns:{columns}"
			role="button"
			tabindex="0"
			onclick={() => (selectedId = e.id)}
			onkeydown={(ev) => {
				if (ev.target !== ev.currentTarget || (ev.key !== 'Enter' && ev.key !== ' ')) return;
				ev.preventDefault();
				selectedId = e.id;
			}}
		>
			<span class="flex min-w-0 items-center gap-2.5" style="padding-left:{10 + depth * 18}px">
				{@render entryIcon(e, 'size-6', 14)}
				{@render newsDot(e.id)}
				<span class="truncate font-medium" title={e.title}>{e.title}</span>
				{#if e.favorite}<Star size={11} class="shrink-0 fill-current text-p2" />{/if}
				{@render flags(e.id)}
			</span>
			<span class="truncate text-[12.5px] text-muted" title={e.username}>{e.username}</span>
			<span class="truncate text-[12.5px] text-muted" title={e.url}>{shortUrl(e.url)}</span>
			<span class="flex justify-end opacity-0 group-hover/row:opacity-100 focus-within:opacity-100">
				{@render quick(t('Copia nome utente'), UserRound, () => copy('username', e.id), !e.username)}
				{@render quick(t('Copia password'), KeyRound, () => copy('password', e.id), false)}
				{@render quick(t('Apri nel browser'), ExternalLink, () => openUrl(e.id), !e.url)}
			</span>
			<span class="truncate text-[12px] text-muted tabular-nums" title={formatStamp(e.updated_at)}>{formatStampDay(e.updated_at)}</span>
			{#if hasBadges}<span class="flex justify-end">{@render expiryBadge(e)}</span>{/if}
			<span class="truncate text-right text-[12px] text-accent" title={path}>{path}</span>
		</div>
	{/if}
{/snippet}

{#snippet groupNode(g: VaultHeader, depth: number)}
	{@const open = !vaultPrefs.closed.includes(g.id)}
	<div class="group flex h-9 items-center rounded-lg hover:bg-hover" style="padding-left:{4 + depth * 18}px">
		<button class="icon-btn size-6" aria-label={open ? t('Comprimi') : t('Espandi')} onclick={() => toggleClosed(g.id)}>
			{#if open}<ChevronDown size={14} />{:else}<ChevronRight size={14} />{/if}
		</button>
		<button class="flex min-w-0 flex-1 items-center gap-2 text-left font-medium" onclick={() => toggleClosed(g.id)}>
			<Folder size={15} class="shrink-0 text-accent" fill="currentColor" fill-opacity="0.2" />
			<span class="truncate text-accent">{g.title}</span>
			<span class="text-[11.5px] font-normal text-muted tabular-nums">{countIn(g.id)}</span>
		</button>
		<span class="mr-1 flex opacity-0 group-hover:opacity-100">
			<button class="icon-btn size-6" title={t('Nuova voce in questo gruppo')} aria-label={t('Nuova voce in questo gruppo')} onclick={() => (editor = { id: null, group: g.id })}><Plus size={13} /></button>
			<button class="icon-btn size-6" title={t('Nuovo sottogruppo')} aria-label={t('Nuovo sottogruppo')} onclick={() => (groupEditor = { id: null, parent: g.id })}><FolderPlus size={13} /></button>
			<button class="icon-btn size-6" aria-label={t('Modifica')} title={t('Modifica')} onclick={() => (groupEditor = { id: g.id, parent: g.parent_id })}><Pencil size={13} /></button>
			<button class="icon-btn size-6 hover:text-p3" aria-label={t('Elimina')} title={t('Elimina')} onclick={() => remove(g)}><Trash2 size={13} /></button>
		</span>
	</div>
	{#if open}
		{#each childGroups(g.id) as sub (sub.id)}{@render groupNode(sub, depth + 1)}{/each}
		{#each childEntries(g.id) as e (e.id)}{@render entryRow(e, depth + 1, false)}{/each}
	{/if}
{/snippet}

{#snippet field(label: string, value: string, opts: { mono?: boolean; secret?: boolean; copyAs?: CopyField; open?: boolean })}
	<div class="group/f border-b border-border py-2.5">
		<div class="mb-0.5 text-[11.5px] font-medium text-muted">{label}</div>
		<div class="flex items-center gap-1">
			<div class="min-w-0 flex-1 break-all {opts.mono ? 'font-mono text-[13px]' : ''}">
				{#if opts.secret && !reveal}{maskDots(value.length)}{:else}{value}{/if}
			</div>
			{#if opts.secret}
				<button class="icon-btn" title={reveal ? t('Nascondi') : t('Mostra')} aria-label={reveal ? t('Nascondi') : t('Mostra')} onclick={() => (reveal = !reveal)}>
					{#if reveal}<EyeOff size={15} />{:else}<Eye size={15} />{/if}
				</button>
			{/if}
			{#if opts.open}<button class="icon-btn" title={t('Apri nel browser')} aria-label={t('Apri nel browser')} onclick={() => openUrl()}><ExternalLink size={15} /></button>{/if}
			{#if opts.copyAs}<button class="icon-btn" title={t('Copia')} aria-label={t('Copia')} onclick={() => copy(opts.copyAs!)}><Copy size={15} /></button>{/if}
		</div>
	</div>
{/snippet}

{#if !status}
	<div class="grid h-full place-items-center text-muted">…</div>
{:else if !unlocked}
	<!-- ============ creazione o sblocco ============ -->
	<div class="grid h-full place-items-center overflow-auto p-6">
		<form
			class="w-full max-w-sm space-y-4"
			onsubmit={(ev) => {
				ev.preventDefault();
				status.exists ? unlock() : create();
			}}
		>
			<div class="flex flex-col items-center gap-2 text-center">
				<span class="grid size-14 place-items-center rounded-2xl bg-active text-accent"><Lock size={26} /></span>
				<h2 class="text-[17px] font-semibold">{status.exists ? t('Vault bloccato') : t('Crea il tuo vault')}</h2>
				<p class="text-[12.5px] text-muted">
					{status.exists
						? t('Inserisci la password master per sbloccare le tue password.')
						: t('Le password sono cifrate sul tuo computer con una password master che non lascia mai il dispositivo. Se la dimentichi non esiste modo di recuperarla, a meno di avere la chiave di recupero.')}
				</p>
			</div>

			{#if status.exists && useRecovery}
				<div>
					<label class="mb-1 block text-[12.5px] font-medium" for="v-rec">{t('Chiave di recupero')}</label>
					<!-- svelte-ignore a11y_autofocus -->
					<input id="v-rec" class="field font-mono" autofocus autocomplete="off" spellcheck="false" bind:value={recoveryKey} placeholder="XXXX-XXXX-…" />
				</div>
			{:else}
				<div>
					<label class="mb-1 block text-[12.5px] font-medium" for="v-pw">{t('Password master')}</label>
					<!-- svelte-ignore a11y_autofocus -->
					<input id="v-pw" type={showPhrase ? 'text' : 'password'} class="field" autofocus autocomplete="off" spellcheck="false" bind:value={pw} />
					{#if !status.exists}
						{@render strengthBar(pwStrength)}
						<p class="mt-1 text-[11.5px] {pw && pw.length < minLen ? 'text-p3' : 'text-muted'}">{t('Consigliati almeno {n} caratteri: meglio una frase lunga.', { n: minLen })}</p>
						<button type="button" class="mt-1 flex items-center gap-1.5 text-[12px] text-muted hover:text-fg" onclick={suggestPhrase}><Dices size={13} />{t('Proponi una frase')}</button>
						{#if showPhrase}<p class="mt-1 text-[11.5px] text-muted">{t('Annota la frase in un posto sicuro, poi riscrivila qui sotto.')}</p>{/if}
					{/if}
				</div>
				{#if !status.exists}
					<div>
						<label class="mb-1 block text-[12.5px] font-medium" for="v-pw2">{t('Ripeti la password')}</label>
						<input id="v-pw2" type="password" class="field" autocomplete="off" bind:value={pw2} />
						{#if pw2 && pw !== pw2}<p class="mt-1 text-[11.5px] text-p3">{t('Le password non coincidono')}</p>{/if}
					</div>
					<label class="flex cursor-pointer items-start gap-2 text-[12.5px]">
						<input type="checkbox" class="mt-0.5 size-3.5 accent-[var(--accent)]" bind:checked={withRecovery} />
						<span>{t('Genera una chiave di recupero (da conservare altrove, per sbloccare il vault se dimentichi la password)')}</span>
					</label>
				{/if}
			{/if}

			{#if error}<p class="text-[12.5px] text-p3" role="alert">{error}</p>{/if}

			<button
				class="btn btn-primary w-full justify-center"
				type="submit"
				disabled={busy || (status.exists ? (useRecovery ? !recoveryKey.trim() : !pw) : !createOk)}
			>
				{#if status.exists}<LockOpen size={14} />{t('Sblocca')}{:else}<ShieldCheck size={14} />{t('Crea vault')}{/if}
			</button>
			{#if status.exists}
				<button
					type="button"
					class="mx-auto block text-[12px] text-muted hover:text-fg"
					onclick={() => {
						useRecovery = !useRecovery;
						error = '';
					}}
				>
					{useRecovery ? t('Usa la password master') : t('Ho dimenticato la password: usa la chiave di recupero')}
				</button>
			{/if}
		</form>
	</div>
{:else}
	<!-- ============ vault sbloccato ============ -->
	<div class="flex h-full min-h-0 flex-col">
		<div class="flex items-center gap-2 border-b border-border {isMobile ? 'px-3 py-2' : 'px-5 py-2.5'}">
			<div class="relative {isMobile ? 'min-w-0 flex-1' : 'max-w-sm flex-1'}">
				<Search size={14} class="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-faint" />
				<input class="field pl-8" placeholder={isMobile ? t('Cerca…') : t('Cerca per titolo, utente o indirizzo…')} bind:value={query} />
			</div>
			{#if isMobile}
				<button class="icon-btn size-10" title={t('Nuova voce')} aria-label={t('Nuova voce')} onclick={() => (editor = { id: null, group: null })}><Plus size={20} /></button>
				<button class="icon-btn size-10" title={t('Nuovo gruppo')} aria-label={t('Nuovo gruppo')} onclick={() => (groupEditor = { id: null, parent: null })}><FolderPlus size={18} /></button>
				<button class="icon-btn size-10 {auditOnly ? 'bg-active' : ''}" title={t('Controllo password')} aria-label={t('Controllo password')} aria-pressed={auditOnly} onclick={() => (auditOnly = !auditOnly)}><ShieldAlert size={18} class={active.size ? 'text-orange-500' : ''} /></button>
				<button class="icon-btn size-10" title={t('Sicurezza')} aria-label={t('Sicurezza')} onclick={() => (securityOpen = true)}><KeyRound size={18} /></button>
				<button class="icon-btn size-10" title={t('Blocca')} aria-label={t('Blocca')} onclick={lockNow}><Lock size={18} /></button>
			{:else}
				<button class="btn btn-primary" onclick={() => (editor = { id: null, group: null })}><Plus size={14} />{t('Nuova voce')}</button>
				<button class="btn" onclick={() => (groupEditor = { id: null, parent: null })}><FolderPlus size={14} />{t('Nuovo gruppo')}</button>
				<div class="flex items-center gap-1">
					<button class="icon-btn" title={t('Comprimi tutto')} aria-label={t('Comprimi tutto')} disabled={!!q || auditOnly} onclick={collapseAll}><ChevronsDownUp size={15} /></button>
					<button class="icon-btn" title={t('Espandi tutto')} aria-label={t('Espandi tutto')} disabled={!!q || auditOnly} onclick={expandAll}><ChevronsUpDown size={15} /></button>
				</div>
				<div class="ml-auto flex items-center gap-1">
					<button class="btn {auditOnly ? 'bg-active' : ''}" aria-pressed={auditOnly} onclick={() => (auditOnly = !auditOnly)}>
						<ShieldAlert size={14} class={active.size ? 'text-orange-500' : ''} />{t('Controllo password')}{#if active.size}<span class="text-muted tabular-nums">{active.size}</span>{/if}
					</button>
					<button class="icon-btn" title={t('Importa / esporta')} aria-label={t('Importa / esporta')} onclick={() => (transferOpen = true)}><FileDown size={15} /></button>
					<button class="icon-btn" title={t('Sicurezza')} aria-label={t('Sicurezza')} onclick={() => (securityOpen = true)}><KeyRound size={15} /></button>
					<button class="btn" onclick={lockNow}><Lock size={14} />{t('Blocca')}</button>
				</div>
			{/if}
		</div>

		<div class="flex min-h-0 flex-1">
			<div class="min-w-0 flex-1 overflow-y-auto px-3 pb-3 {isMobile ? 'pt-3' : ''}" data-scroll="y">
				{#if !isMobile && entries.length}{@render columnHeads()}{/if}
				{#if auditOnly && !q}
					<div class="space-y-1.5 px-2 py-2 text-[12.5px]">
						<div class="flex flex-wrap items-center gap-x-4 gap-y-1">
							{#each ['reused', 'weak', 'pattern', 'old'] as const as k}
								{@const I = ISSUES[k].icon}
								<span class="flex items-center gap-1.5 {ISSUES[k].color}"><I size={14} />{t(ISSUES[k].label)}<span class="tabular-nums">{issueCount(k)}</span></span>
							{/each}
						</div>
						<div class="flex flex-wrap items-center gap-2">
							<span class="text-muted">{t('Segnala come vecchie le password non cambiate da')}</span>
							<div class="w-36">
								<Select
									value={String(vaultPrefs.oldAfter)}
									options={OLD_CHOICES.map((m) => ({ value: String(m), label: m === 0 ? t('Mai') : m === 12 ? t('1 anno') : t('{n} anni', { n: m / 12 }) }))}
									onchange={(v) => {
										setOldAfter(Number(v));
										void reloadAudit();
									}}
								/>
							</div>
						</div>
						<p class="text-muted">{t('Sono solo suggerimenti: non sei obbligato a cambiare nulla. Dal dettaglio di una voce puoi ignorarne le segnalazioni.')}</p>
					</div>
					{#each flagged as e (e.id)}{@render entryRow(e, 0, true)}{:else}
						<p class="px-3 py-6 text-center text-muted">{t('Nessuna segnalazione')}</p>
					{/each}
					{#if ignoredCount}
						<div class="px-2 pt-4 pb-1 text-[11px] font-semibold tracking-wider text-faint uppercase">{t('Ignorate')} · {ignoredCount}</div>
						{#each ignoredList as e (e.id)}{@render entryRow(e, 0, true)}{/each}
					{/if}
				{:else if q}
					{#each found as e (e.id)}{@render entryRow(e, 0, true)}{:else}
						<p class="px-3 py-6 text-center text-muted">{t('Nessun risultato')}</p>
					{/each}
				{:else}
					{#if favorites.length}
						{@const favOpen = !vaultPrefs.closed.includes(FAVORITES)}
						<button class="flex h-9 w-full items-center gap-2 rounded-lg pl-1 text-left text-p2 hover:bg-hover" aria-expanded={favOpen} onclick={() => toggleClosed(FAVORITES)}>
							<span class="grid size-6 shrink-0 place-items-center">{#if favOpen}<ChevronDown size={14} />{:else}<ChevronRight size={14} />{/if}</span>
							<span class="text-[11px] font-semibold tracking-wider uppercase">{t('Preferiti')}</span>
							<span class="text-[11.5px] text-muted tabular-nums">{favorites.length}</span>
						</button>
						{#if favOpen}
							{#each favorites as e (e.id)}{@render entryRow(e, 0, true)}{/each}
						{/if}
						<div class="h-3"></div>
					{/if}
					{#each childGroups(null) as g (g.id)}{@render groupNode(g, 0)}{/each}
					{#each childEntries(null) as e (e.id)}{@render entryRow(e, 0, false)}{/each}
					{#if !vault.headers.length}
						<div class="px-3 py-16 text-center text-muted">
							<KeyRound size={28} class="mx-auto mb-2 text-faint" />
							<p>{t('Il vault è vuoto.')}</p>
							<p class="text-[12.5px]">{t('Aggiungi la prima voce, oppure importa un file CSV da un altro gestore di password.')}</p>
						</div>
					{/if}
				{/if}
			</div>

			{#if entry}
				{@const Icon = vaultIcon(entry.icon?.name)}
				{@const exp = daysToExpiry(entry.expires_at)}
				<aside class="flex flex-col bg-elev {isMobile ? 'fixed inset-0 z-30' : 'w-[360px] shrink-0 border-l border-border'}" style={isMobile ? 'padding-top: env(safe-area-inset-top); padding-bottom: env(safe-area-inset-bottom)' : undefined}>
					<div class="flex items-center gap-2 border-b border-border px-4 py-3">
						<span class="grid size-9 shrink-0 place-items-center rounded-lg" style="background:color-mix(in srgb, {entry.icon?.color || 'var(--accent)'} 18%, transparent); color:{entry.icon?.color || 'var(--accent)'}"><Icon size={18} /></span>
						<div class="min-w-0 flex-1">
							<div class="truncate text-[14.5px] font-semibold">{entry.title}</div>
							{#if entry.group_id}<div class="truncate text-[12px] text-muted">{groupPath(entry.group_id)}</div>{/if}
						</div>
						<button class="icon-btn {entry.favorite ? 'text-p2' : ''}" title={t('Preferito')} aria-label={t('Preferito')} onclick={toggleFav}><Star size={15} class={entry.favorite ? 'fill-current' : ''} /></button>
						<button class="icon-btn" title={t('Modifica')} aria-label={t('Modifica')} onclick={() => (editor = { id: entry.id, group: null })}><Pencil size={15} /></button>
						<button class="icon-btn hover:text-p3" title={t('Elimina')} aria-label={t('Elimina')} onclick={() => remove({ id: entry.id, title: entry.title, kind: 'entry' })}><Trash2 size={15} /></button>
						<button class="icon-btn" title={t('Chiudi')} aria-label={t('Chiudi')} onclick={() => (selectedId = null)}><X size={15} /></button>
					</div>
					<div class="flex-1 overflow-y-auto px-4 pb-4" data-scroll="y">
						{#if entry.username}{@render field(t('Nome utente'), entry.username, { copyAs: 'username' })}{/if}
						{#if entry.password}{@render field(t('Password'), entry.password, { mono: true, secret: true, copyAs: 'password' })}{/if}
						{@render field(t('URL'), entry.url || '—', { copyAs: entry.url ? 'url' : undefined, open: !!entry.url })}
						{#if finding}
							{#if active.has(entry.id)}
								<div class="my-2.5 space-y-2 rounded-lg border border-border bg-hover/40 px-3 py-2.5 text-[12.5px]">
									{#each issuesOf(finding) as k (k)}
										{@const I = ISSUES[k].icon}
										<div>
											<div class="flex items-start gap-2 {ISSUES[k].color}"><I size={14} class="mt-0.5 shrink-0" /><span><b class="font-semibold">{t(ISSUES[k].label)}.</b> {issueText(k, finding)}</span></div>
											{#if related(k, finding).length}
												<div class="mt-1 flex flex-wrap gap-1 pl-6">
													{#each related(k, finding) as h (h.id)}
														<button class="max-w-full truncate rounded-md bg-hover px-1.5 py-0.5 text-[11.5px] hover:bg-active" title={groupPath(h.parent_id)} onclick={() => (selectedId = h.id)}>{h.title}</button>
													{/each}
												</div>
											{/if}
										</div>
									{/each}
									<button class="text-[12px] text-muted underline hover:text-fg" onclick={() => ignoreFinding(finding)}>{t('Ignora per questa voce')}</button>
								</div>
							{:else}
								<div class="flex justify-between border-b border-border py-2 text-[12px] text-muted">
									<span>{t('Segnalazioni ignorate')}</span>
									<button class="underline hover:text-fg" onclick={() => restoreFinding(entry.id)}>{t('Mostra di nuovo')}</button>
								</div>
							{/if}
						{/if}
						{#if entry.totp}
							<div class="border-b border-border py-2.5">
								<div class="mb-0.5 text-[11.5px] font-medium text-muted">{t('Codice a due fattori (TOTP)')}</div>
								<div class="flex items-center gap-3">
									<span class="font-mono text-[22px] font-semibold tracking-widest tabular-nums">{code ? code.code.replace(/^(\d{3})(\d+)$/, '$1 $2') : '——— ———'}</span>
									{#if code}
										{@const r = 9}
										{@const c = 2 * Math.PI * r}
										<svg width="24" height="24" viewBox="0 0 24 24" class="-rotate-90" aria-label={t('{n} s alla scadenza', { n: code.left })}>
											<circle cx="12" cy="12" r={r} fill="none" stroke="var(--hover)" stroke-width="3" />
											<circle cx="12" cy="12" r={r} fill="none" stroke={code.left <= 5 ? 'var(--p3)' : 'var(--accent)'} stroke-width="3" stroke-linecap="round" stroke-dasharray={c} stroke-dashoffset={c * (1 - code.left / code.period)} />
										</svg>
										<span class="text-[12px] text-muted tabular-nums">{code.left} s</span>
									{/if}
									<button class="icon-btn ml-auto" title={t('Copia')} aria-label={t('Copia')} onclick={() => copy('totp')}><Copy size={15} /></button>
								</div>
							</div>
						{/if}
						{#if entry.notes}
							<div class="border-b border-border py-2.5">
								<div class="mb-0.5 flex items-center text-[11.5px] font-medium text-muted">{t('Note')}<button class="icon-btn ml-auto size-6" title={t('Copia')} aria-label={t('Copia')} onclick={() => copy('notes')}><Copy size={13} /></button></div>
								<!-- testo semplice: mai interpretato come markdown o HTML -->
								<p class="text-[13px] break-words whitespace-pre-wrap">{entry.notes}</p>
							</div>
						{/if}
						<dl class="space-y-1.5 py-3 text-[12px]">
							{#if entry.expires_at}
								<div class="flex justify-between"><dt class="text-muted">{t('Scadenza')}</dt><dd class={exp !== null && exp < 0 ? 'font-medium text-p3' : exp !== null && exp <= 14 ? 'font-medium text-p2' : ''}>{formatDayShort(entry.expires_at.slice(0, 10))}{expiryText(entry.expires_at) ? ' · ' + expiryText(entry.expires_at) : ''}</dd></div>
							{/if}
							<div class="flex justify-between"><dt class="text-muted">{t('Creata')}</dt><dd>{formatStamp(entry.created_at)}</dd></div>
							<div class="flex justify-between"><dt class="text-muted">{t('Modificata')}</dt><dd>{formatStamp(entry.updated_at)}</dd></div>
						</dl>
						{#if entry.history?.length}
							<details class="rounded-lg border border-border px-3 py-2 text-[12.5px]">
								<summary class="cursor-pointer font-medium">{t('Password precedenti ({n})', { n: entry.history.length })}</summary>
								<ul class="mt-2 space-y-1.5">
									{#each entry.history as h}
										<li class="flex items-center justify-between gap-2">
											<span class="font-mono break-all">{reveal ? h.password : maskDots(h.password.length)}</span>
											<span class="shrink-0 text-[11.5px] text-muted">{formatStamp(h.changed_at)}</span>
										</li>
									{/each}
								</ul>
							</details>
						{/if}
					</div>
				</aside>
			{/if}
		</div>
	</div>
{/if}

{#if newRecovery}
	<div class="fixed inset-0 z-50 grid place-items-center bg-black/50 p-4">
		<div class="w-full max-w-md space-y-4 rounded-2xl border border-border bg-elev p-5 shadow-pop" role="dialog" aria-modal="true" aria-label={t('Chiave di recupero')}>
			<h3 class="text-[15px] font-semibold">{t('Chiave di recupero')}</h3>
			<p class="text-[12.5px] text-muted">{t('Conservala in un posto sicuro, fuori da questo computer (per esempio stampata). Viene mostrata una sola volta e permette di sbloccare il vault se dimentichi la password master.')}</p>
			<div class="rounded-lg bg-hover p-3 text-center font-mono text-[15px] font-semibold tracking-wider break-all select-all">{newRecovery}</div>
			<label class="flex cursor-pointer items-start gap-2 text-[12.5px]">
				<input type="checkbox" class="mt-0.5 size-3.5 accent-[var(--accent)]" bind:checked={recoveryAck} />
				<span>{t("L'ho salvata in un posto sicuro")}</span>
			</label>
			<div class="flex justify-end">
				<button class="btn btn-primary" disabled={!recoveryAck} onclick={() => (newRecovery = null)}><Check size={14} />{t('Continua')}</button>
			</div>
		</div>
	</div>
{/if}

{#if editor}
	<VaultEntryEditor id={editor.id} defaultGroup={editor.group} groups={groups} {groupPath} onclose={() => (editor = null)} onsaved={onSaved} />
{/if}
{#if groupEditor}
	<VaultGroupEditor id={groupEditor.id} parent={groupEditor.parent} groups={groups} {groupPath} onclose={() => (groupEditor = null)} onsaved={() => { groupEditor = null; reloadHeaders(); }} />
{/if}
{#if securityOpen}
	<VaultSecurity onclose={() => (securityOpen = false)} />
{/if}
{#if transferOpen}
	<VaultTransfer onclose={() => (transferOpen = false)} onchanged={reloadHeaders} />
{/if}
