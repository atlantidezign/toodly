<script lang="ts">
	import { Dices, Eye, EyeOff, RefreshCw, ScanLine } from '@lucide/svelte';
	import { scan, Format, checkPermissions, requestPermissions } from '@tauri-apps/plugin-barcode-scanner';
	import { isMobile } from '../platform';
	import Modal from './Modal.svelte';
	import Select from './Select.svelte';
	import { t, i18n } from '../i18n.svelte';
	import { showToast } from '../nav.svelte';
	import { vaultApi, strength, type VaultHeader, type EntryPayload, type VaultTotp, type GenOptions, type PhraseOptions } from '../vault';
	import { vaultErrorText } from '../vault.svelte';
	import { VAULT_ICONS, VAULT_COLORS } from '../vaulticons';

	let {
		id,
		defaultGroup,
		groups,
		groupPath,
		onclose,
		onsaved
	}: { id: string | null; defaultGroup: string | null; groups: VaultHeader[]; groupPath: (id: string | null) => string; onclose: () => void; onsaved: (id: string) => void } = $props();

	let open = $state(true);
	let ready = $state(false);
	let error = $state('');
	let busy = $state(false);
	let showPw = $state(false);

	let title = $state('');
	let username = $state('');
	let password = $state('');
	let url = $state('');
	let notes = $state('');
	let groupId = $state('');
	let expires = $state('');
	let favorite = $state(false);
	let iconName = $state('key');
	let iconColor = $state(VAULT_COLORS[0]);
	let totpText = $state('');
	let totpKept = $state<VaultTotp | null>(null);
	let history = $state<EntryPayload['history']>([]);

	// generatore
	let genOpen = $state(false);
	let gen = $state<GenOptions>({ length: 20, lower: true, upper: true, digits: true, symbols: true, exclude_ambiguous: false });
	/** caratteri a caso oppure una frase di parole */
	let genWords = $state(false);
	let phrase = $state<PhraseOptions>({ words: 6, lang: i18n.lang, separator: '-', capitalize: false, number: false });
	const separators = $derived([
		{ value: '-', label: t('Trattino') },
		{ value: ' ', label: t('Spazio') },
		{ value: '.', label: t('Punto') },
		{ value: '_', label: t('Trattino basso') }
	]);

	let started = false;
	$effect(() => {
		if (started) return;
		started = true;
		(async () => {
			if (id) {
				try {
					const it = await vaultApi.get(id);
					if (it.kind === 'entry') {
						title = it.title;
						username = it.username;
						password = it.password;
						url = it.url;
						notes = it.notes;
						groupId = it.group_id ?? '';
						expires = it.expires_at ? it.expires_at.slice(0, 10) : '';
						favorite = it.favorite;
						iconName = it.icon?.name ?? 'key';
						iconColor = it.icon?.color ?? VAULT_COLORS[0];
						totpKept = it.totp;
						totpText = it.totp ? it.totp.secret_b32 : '';
						history = it.history ?? [];
					}
				} catch (e) {
					error = vaultErrorText(e);
				}
			} else {
				groupId = defaultGroup ?? '';
			}
			ready = true;
		})();
	});
	$effect(() => {
		if (!open) onclose();
	});

	const groupOptions = $derived([
		{ value: '', label: t('Nessun gruppo') },
		...groups.map((g) => ({ value: g.id, label: groupPath(g.id) })).sort((a, b) => a.label.localeCompare(b.label))
	]);
	const pwStrength = $derived(strength(password));
	const strengthColors = ['bg-hover', 'bg-p3', 'bg-p2', 'bg-p1', 'bg-accent'];

	async function regenerate() {
		try {
			password = genWords ? await vaultApi.passphrase(phrase) : await vaultApi.generate(gen);
			showPw = true;
		} catch (e) {
			error = vaultErrorText(e);
		}
	}
	function openGen() {
		genOpen = !genOpen;
		if (genOpen && !password) regenerate();
	}

	/** Telefono: legge con la fotocamera il QR che i siti mostrano per attivare l'autenticatore. */
	async function scanTotp() {
		try {
			let p = await checkPermissions();
			if (p !== 'granted') p = await requestPermissions();
			if (p !== 'granted') {
				showToast(t('Serve il permesso di usare la fotocamera.'));
				return;
			}
			const r = await scan({ windowed: false, formats: [Format.QRCode] });
			totpText = r.content;
		} catch (e) {
			if (!/cancel/i.test(String(e))) showToast(String(e));
		}
	}

	async function buildTotp(): Promise<VaultTotp | null> {
		const raw = totpText.trim();
		if (!raw) return null;
		if (/^otpauth:\/\//i.test(raw)) return await vaultApi.parseOtpauth(raw);
		const secret = raw.replace(/[\s-]/g, '').toUpperCase();
		// un segreto invariato mantiene algoritmo, cifre e periodo già salvati
		if (totpKept && totpKept.secret_b32 === secret) return totpKept;
		return { secret_b32: secret, algo: 'SHA1', digits: 6, period: 30, issuer: '' };
	}

	async function save() {
		if (busy) return;
		error = '';
		if (!title.trim()) {
			error = t('Il titolo è obbligatorio');
			return;
		}
		busy = true;
		try {
			const payload: EntryPayload = {
				kind: 'entry',
				group_id: groupId || null,
				title: title.trim(),
				username,
				password,
				url: url.trim(),
				notes,
				totp: await buildTotp(),
				icon: { name: iconName, color: iconColor },
				expires_at: expires || null,
				favorite,
				history
			};
			const saved = await vaultApi.save(id, payload);
			onsaved(saved.id);
		} catch (e) {
			error = vaultErrorText(e);
		} finally {
			busy = false;
		}
	}
</script>

<Modal bind:open title={id ? t('Modifica voce') : t('Nuova voce')} width={520}>
	{#if !ready}
		<p class="py-6 text-center text-muted">…</p>
	{:else}
		<form class="space-y-3.5 text-[13px]" onsubmit={(e) => { e.preventDefault(); save(); }}>
			<div class="flex items-end gap-3">
				<div class="flex-1">
					<label class="mb-1 block text-[12.5px] font-medium" for="ve-title">{t('Titolo')}</label>
					<!-- svelte-ignore a11y_autofocus -->
					<input id="ve-title" class="field" autofocus bind:value={title} />
				</div>
				<label class="mb-1.5 flex cursor-pointer items-center gap-1.5 text-[12.5px]"><input type="checkbox" class="size-3.5 accent-[var(--accent)]" bind:checked={favorite} />{t('Preferito')}</label>
			</div>

			<div>
				<div class="mb-1 text-[12.5px] font-medium">{t('Icona')}</div>
				<div class="flex flex-wrap items-center gap-1">
					{#each Object.entries(VAULT_ICONS) as [name, Ico] (name)}
						<button type="button" class="grid size-8 place-items-center rounded-md border {iconName === name ? 'border-accent bg-active' : 'border-transparent hover:bg-hover'}" title={name} aria-label={name} aria-pressed={iconName === name} onclick={() => (iconName = name)}><Ico size={15} /></button>
					{/each}
				</div>
				<div class="mt-1.5 flex items-center gap-1.5">
					{#each VAULT_COLORS as c (c)}
						<button type="button" class="size-5 rounded-full border-2 {iconColor === c ? 'border-fg' : 'border-transparent'}" style="background:{c}" aria-label={c} aria-pressed={iconColor === c} onclick={() => (iconColor = c)}></button>
					{/each}
				</div>
			</div>

			<div class="grid grid-cols-2 gap-3">
				<div>
					<label class="mb-1 block text-[12.5px] font-medium" for="ve-user">{t('Nome utente')}</label>
					<input id="ve-user" class="field" autocomplete="off" spellcheck="false" bind:value={username} />
				</div>
				<div>
					<div class="mb-1 text-[12.5px] font-medium">{t('Gruppo')}</div>
					<Select value={groupId} options={groupOptions} onchange={(v) => (groupId = v)} />
				</div>
			</div>

			<div>
				<label class="mb-1 block text-[12.5px] font-medium" for="ve-pw">{t('Password')}</label>
				<div class="flex gap-1.5">
					<input id="ve-pw" class="field font-mono" type={showPw ? 'text' : 'password'} autocomplete="off" spellcheck="false" bind:value={password} />
					<button type="button" class="icon-btn shrink-0" title={showPw ? t('Nascondi') : t('Mostra')} aria-label={showPw ? t('Nascondi') : t('Mostra')} onclick={() => (showPw = !showPw)}>
						{#if showPw}<EyeOff size={15} />{:else}<Eye size={15} />{/if}
					</button>
					<button type="button" class="btn shrink-0" onclick={openGen}><Dices size={14} />{t('Genera')}</button>
				</div>
				{#if password}
					<div class="mt-1.5 flex gap-1">
						{#each [1, 2, 3, 4] as i}<span class="h-1 flex-1 rounded-full {pwStrength >= i ? strengthColors[pwStrength] : 'bg-hover'}"></span>{/each}
					</div>
				{/if}
				{#if genOpen}
					<div class="mt-2 space-y-2 rounded-lg border border-border bg-hover/40 p-3">
						<div class="flex gap-1.5">
							{#each [false, true] as words}
								<button type="button" class="btn {genWords === words ? 'bg-active' : ''}" aria-pressed={genWords === words} onclick={() => { genWords = words; regenerate(); }}>{words ? t('Frase di parole') : t('Caratteri')}</button>
							{/each}
						</div>
						{#if genWords}
							<div class="flex items-center gap-3">
								<span class="w-20 text-[12.5px]">{t('Parole')}: {phrase.words}</span>
								<input type="range" min="4" max="10" class="flex-1 accent-[var(--accent)]" bind:value={phrase.words} onchange={regenerate} />
								<button type="button" class="icon-btn" title={t('Rigenera')} aria-label={t('Rigenera')} onclick={regenerate}><RefreshCw size={14} /></button>
							</div>
							<div class="flex flex-wrap items-center gap-x-4 gap-y-2 text-[12.5px]">
								<div class="w-32"><Select value={phrase.lang} options={[{ value: 'it', label: 'Italiano' }, { value: 'en', label: 'English' }]} onchange={(v) => { phrase.lang = v === 'en' ? 'en' : 'it'; regenerate(); }} /></div>
								<div class="w-36"><Select value={phrase.separator} options={separators} onchange={(v) => { phrase.separator = v; regenerate(); }} /></div>
								<label class="flex items-center gap-1.5"><input type="checkbox" class="accent-[var(--accent)]" bind:checked={phrase.capitalize} onchange={regenerate} />{t('Iniziali maiuscole')}</label>
								<label class="flex items-center gap-1.5"><input type="checkbox" class="accent-[var(--accent)]" bind:checked={phrase.number} onchange={regenerate} />{t('Aggiungi un numero')}</label>
							</div>
						{:else}
						<div class="flex items-center gap-3">
							<span class="w-20 text-[12.5px]">{t('Lunghezza')}: {gen.length}</span>
							<input type="range" min="8" max="64" class="flex-1 accent-[var(--accent)]" bind:value={gen.length} onchange={regenerate} />
							<button type="button" class="icon-btn" title={t('Rigenera')} aria-label={t('Rigenera')} onclick={regenerate}><RefreshCw size={14} /></button>
						</div>
						<div class="flex flex-wrap gap-x-4 gap-y-1 text-[12.5px]">
							<label class="flex items-center gap-1.5"><input type="checkbox" class="accent-[var(--accent)]" bind:checked={gen.lower} onchange={regenerate} />a-z</label>
							<label class="flex items-center gap-1.5"><input type="checkbox" class="accent-[var(--accent)]" bind:checked={gen.upper} onchange={regenerate} />A-Z</label>
							<label class="flex items-center gap-1.5"><input type="checkbox" class="accent-[var(--accent)]" bind:checked={gen.digits} onchange={regenerate} />0-9</label>
							<label class="flex items-center gap-1.5"><input type="checkbox" class="accent-[var(--accent)]" bind:checked={gen.symbols} onchange={regenerate} />!@#…</label>
							<label class="flex items-center gap-1.5"><input type="checkbox" class="accent-[var(--accent)]" bind:checked={gen.exclude_ambiguous} onchange={regenerate} />{t('Evita caratteri ambigui (0 O l 1)')}</label>
						</div>
						{/if}
					</div>
				{/if}
			</div>

			<div>
				<label class="mb-1 block text-[12.5px] font-medium" for="ve-url">{t('URL')}</label>
				<input id="ve-url" class="field" autocomplete="off" spellcheck="false" placeholder="https://" bind:value={url} />
			</div>

			<div>
				<label class="mb-1 block text-[12.5px] font-medium" for="ve-totp">{t('Segreto TOTP o link otpauth://')}</label>
				<div class="flex gap-2">
					<input id="ve-totp" class="field flex-1 font-mono" autocomplete="off" spellcheck="false" bind:value={totpText} />
					{#if isMobile}<button type="button" class="icon-btn size-10 shrink-0" title={t('Scansiona il QR')} aria-label={t('Scansiona il QR')} onclick={scanTotp}><ScanLine size={18} /></button>{/if}
				</div>
				<p class="mt-1 text-[11.5px] text-muted">{t('Incolla la chiave che ti mostra il servizio quando attivi l\'autenticazione a due fattori. Il codice si calcola qui, sul tuo computer.')}</p>
			</div>

			<div class="grid grid-cols-2 gap-3">
				<div>
					<label class="mb-1 block text-[12.5px] font-medium" for="ve-exp">{t('Scadenza della password')}</label>
					<input id="ve-exp" type="date" class="field" bind:value={expires} />
				</div>
			</div>

			<div>
				<label class="mb-1 block text-[12.5px] font-medium" for="ve-notes">{t('Note')}</label>
				<textarea id="ve-notes" class="field min-h-20" rows="3" bind:value={notes}></textarea>
			</div>

			{#if error}<p class="text-[12.5px] text-p3" role="alert">{error}</p>{/if}
			<div class="flex justify-end gap-2">
				<button type="button" class="btn" onclick={() => (open = false)}>{t('Annulla')}</button>
				<button type="submit" class="btn btn-primary" disabled={busy}>{t('Salva')}</button>
			</div>
		</form>
	{/if}
</Modal>
