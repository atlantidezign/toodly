<script lang="ts">
	import { Check, Dices } from '@lucide/svelte';
	import Modal from './Modal.svelte';
	import { t, i18n } from '../i18n.svelte';
	import { showToast, askConfirm } from '../nav.svelte';
	import { vaultApi, strength, vaultErrorKey, type VaultOverwritten } from '../vault';
	import { vault, vaultErrorText } from '../vault.svelte';

	import { reloadHeaders } from '../vault.svelte';
	let { onclose }: { onclose: () => void } = $props();
	let open = $state(true);
	$effect(() => {
		if (!open) onclose();
	});

	let oldPw = $state('');
	let newPw = $state('');
	let newPw2 = $state('');
	/** la frase proposta si legge in chiaro: va annotata e ripetuta */
	let showPhrase = $state(false);
	async function suggestPhrase() {
		try {
			newPw = await vaultApi.passphrase({ lang: i18n.lang });
			newPw2 = '';
			showPhrase = true;
		} catch (e) {
			error = vaultErrorText(e);
		}
	}
	let error = $state('');
	let busy = $state(false);
	let recovery = $state<string | null>(null);
	let ack = $state(false);

	const minLen = $derived(vault.status?.min_password_len ?? 12);
	const ok = $derived(!!oldPw && newPw.length > 0 && newPw === newPw2);
	const st = $derived(strength(newPw));
	const colors = ['bg-hover', 'bg-p3', 'bg-p2', 'bg-p1', 'bg-accent'];

	/** Sotto la lunghezza consigliata la password si usa solo dopo una conferma esplicita. */
	function change() {
		if (!ok || busy) return;
		if (newPw.length >= minLen) return void doChange(false);
		askConfirm({
			title: t('Password non sicura'),
			message: t('Questa password ha meno di {n} caratteri ed è facile da indovinare: chi ottiene il file del vault potrebbe aprirlo. Vuoi usarla comunque?', { n: minLen }),
			label: t('Usa comunque'),
			danger: true,
			run: () => doChange(true)
		});
	}
	async function doChange(allowWeak: boolean) {
		if (busy) return;
		busy = true;
		error = '';
		try {
			await vaultApi.changePassword(oldPw, newPw, allowWeak);
			oldPw = newPw = newPw2 = '';
			showPhrase = false;
			showToast(t('Password master cambiata'));
		} catch (e) {
			if (vaultErrorKey(e).key === 'Questa password è tra le più comuni') {
				askConfirm({
					title: t('Password non sicura'),
					message: t('Questa password è tra le più usate, o è fatta allo stesso modo: è tra le prime che si provano. Vuoi usarla comunque?'),
					label: t('Usa comunque'),
					danger: true,
					run: () => doChange(true)
				});
			} else error = vaultErrorText(e);
		} finally {
			busy = false;
		}
	}
	let kept = $state<VaultOverwritten[]>([]);
	async function loadKept() {
		try {
			kept = await vaultApi.overwrittenList();
		} catch {
			kept = [];
		}
	}
	loadKept();
	async function restoreKept(k: VaultOverwritten) {
		error = '';
		try {
			await vaultApi.overwrittenRestore(k.seq);
			showToast(t('Voce ripristinata come nuova'));
			await Promise.all([loadKept(), reloadHeaders()]);
		} catch (e) {
			error = vaultErrorText(e);
		}
	}
	async function dropKept(k: VaultOverwritten) {
		try {
			await vaultApi.overwrittenDiscard(k.seq);
			await loadKept();
		} catch (e) {
			error = vaultErrorText(e);
		}
	}
	async function newRecovery() {
		error = '';
		try {
			recovery = await vaultApi.setRecovery();
			ack = false;
		} catch (e) {
			error = vaultErrorText(e);
		}
	}
</script>

<Modal bind:open title={t('Sicurezza del vault')} width={460}>
	<div class="space-y-6 text-[13px]">
		<form class="space-y-3" onsubmit={(e) => { e.preventDefault(); change(); }}>
			<h4 class="text-[11.5px] font-semibold tracking-wider text-accent uppercase">{t('Cambia la password master')}</h4>
			<input type="password" class="field" autocomplete="off" placeholder={t('Password attuale')} aria-label={t('Password attuale')} bind:value={oldPw} />
			<div>
				<input type={showPhrase ? 'text' : 'password'} class="field" autocomplete="off" spellcheck="false" placeholder={t('Nuova password')} aria-label={t('Nuova password')} bind:value={newPw} />
				<div class="mt-1.5 flex gap-1">{#each [1, 2, 3, 4] as i}<span class="h-1 flex-1 rounded-full {st >= i ? colors[st] : 'bg-hover'}"></span>{/each}</div>
				<p class="mt-1 text-[11.5px] {newPw && newPw.length < minLen ? 'text-p3' : 'text-muted'}">{t('Consigliati almeno {n} caratteri: meglio una frase lunga.', { n: minLen })}</p>
				<button type="button" class="mt-1 flex items-center gap-1.5 text-[12px] text-muted hover:text-fg" onclick={suggestPhrase}><Dices size={13} />{t('Proponi una frase')}</button>
				{#if showPhrase}<p class="mt-1 text-[11.5px] text-muted">{t('Annota la frase in un posto sicuro, poi riscrivila qui sotto.')}</p>{/if}
			</div>
			<input type="password" class="field" autocomplete="off" placeholder={t('Ripeti la nuova password')} aria-label={t('Ripeti la nuova password')} bind:value={newPw2} />
			{#if newPw2 && newPw !== newPw2}<p class="text-[12px] text-p3">{t('Le password non coincidono')}</p>{/if}
			<button type="submit" class="btn btn-primary" disabled={!ok || busy}>{t('Cambia password')}</button>
		</form>

		<div class="space-y-2">
			<h4 class="text-[11.5px] font-semibold tracking-wider text-accent uppercase">{t('Chiave di recupero')}</h4>
			<p class="text-[12px] text-muted">{t('Genera una nuova chiave: quella precedente smette di funzionare. Viene mostrata una sola volta.')}</p>
			{#if recovery}
				<div class="rounded-lg bg-hover p-3 text-center font-mono text-[14px] font-semibold tracking-wider break-all select-all">{recovery}</div>
				<label class="flex cursor-pointer items-start gap-2 text-[12.5px]"><input type="checkbox" class="mt-0.5 size-3.5 accent-[var(--accent)]" bind:checked={ack} /><span>{t("L'ho salvata in un posto sicuro")}</span></label>
				<button class="btn" disabled={!ack} onclick={() => (recovery = null)}><Check size={14} />{t('Fatto')}</button>
			{:else}
				<button class="btn" onclick={newRecovery}>{t('Genera una nuova chiave di recupero')}</button>
			{/if}
		</div>
		{#if kept.length}
			<div class="space-y-2">
				<h4 class="text-[11.5px] font-semibold tracking-wider text-accent uppercase">{t('Versioni sostituite dalla sincronizzazione')}</h4>
				<p class="text-[12px] text-muted">{t('Se hai modificato la stessa voce su due dispositivi, vince l’ultima modifica. La versione sostituita resta qui per 30 giorni: puoi ripristinarla come voce nuova.')}</p>
				<ul class="space-y-1.5">
					{#each kept as k (k.seq)}
						<li class="flex items-center gap-2 rounded-lg bg-hover px-3 py-2">
							<span class="min-w-0 flex-1 truncate">{k.header.title}<span class="ml-2 text-[11.5px] text-muted">{new Date(k.archived_at).toLocaleString()}</span></span>
							<button class="btn" onclick={() => restoreKept(k)}>{t('Ripristina')}</button>
							<button class="btn" onclick={() => dropKept(k)}>{t('Elimina')}</button>
						</li>
					{/each}
				</ul>
			</div>
		{/if}
		{#if error}<p class="text-[12.5px] text-p3" role="alert">{error}</p>{/if}
	</div>
</Modal>
