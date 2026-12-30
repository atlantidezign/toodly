<script lang="ts">
	import { untrack } from 'svelte';
	import { FolderPlus, RefreshCcw, KeyRound } from '@lucide/svelte';
	import Modal from './Modal.svelte';
	import { ui, showToast, askConfirm } from '../nav.svelte';
	import { store } from '../store.svelte';
	import { importAppendSets, importReplace, hasAppData, backupLabel, type Backup } from '../backup';
	import { notifyDataChanged } from '../windowing';
	import { vaultApi } from '../vault';
	import { vaultErrorText, refreshStatus } from '../vault.svelte';
	import { setShowVault } from '../uiprefs.svelte';
	import { t as tt } from '../i18n.svelte';

	let open = $state(false);
	let plan = $state<Backup | null>(null);
	let busy = $state(false);
	const sets = $derived(!!plan?.workspaces.length);
	const notes = $derived(!!plan?.memos.length);
	const app = $derived(!!plan && hasAppData(plan));
	/** cosa fa «Sovrascrivi» con un backup senza set di dati (quelli attuali restano) */
	const partialText = $derived(
		[notes ? tt('Le note attuali vengono sostituite da quelle del backup.') : '', app ? tt('Finestre e preferenze tornano quelle del backup: le finestre aperte vengono chiuse e ricreate.') : '', tt('I set di dati restano come sono.')].filter(Boolean).join(' ')
	);

	$effect(() => {
		const p = ui.importPlan;
		if (!p) return;
		untrack(() => {
			plan = p;
			open = true;
		});
	});
	$effect(() => {
		if (!open) ui.importPlan = null;
	});

	async function run(fn: (b: Backup) => Promise<void>, done: string, reload = true) {
		const b = plan;
		if (!b || busy) return;
		busy = true;
		try {
			await fn(b);
			if (reload) {
				await store.reload();
				notifyDataChanged();
			}
			showToast(done);
		} catch (e) {
			console.error(e);
			showToast(tt('Importazione non riuscita'));
		} finally {
			busy = false;
			open = false;
		}
	}

	function replaceAll() {
		const b = plan;
		if (!b) return;
		open = false;
		askConfirm({
			title: sets ? tt('Sostituire tutti i dati?') : tt('Sostituire con il contenuto del backup?'),
			message: !sets ? partialText + ' ' + tt('L\'operazione non si può annullare.') : tt('Tutti i set di dati attuali verranno eliminati e sostituiti da quelli del backup; le finestre aperte saranno chiuse e ricreate come nel backup. L’operazione non è annullabile.'),
			label: sets ? tt('Elimina tutto e importa') : tt('Sostituisci'),
			danger: true,
			run: async () => {
				try {
					await importReplace(b);
					if (!b.workspaces.length) showToast(tt('Backup ripristinato'));
				} catch (e) {
					console.error(e);
					showToast(tt('Importazione non riuscita'));
				}
			}
		});
	}

	/** Il vault si ripristina a parte, con le stesse regole della sua copia di sicurezza; poi si torna al resto del backup. */
	async function restoreVault() {
		const b = plan;
		if (!b || busy) return;
		const st = await vaultApi.status().catch(() => null);
		if (!st) return showToast(tt('Operazione non riuscita'));
		if (st.exists && !st.unlocked) return showToast(tt('Prima sblocca il vault attuale, poi ripeti l\'importazione'));
		open = false;
		const go = async () => {
			try {
				await vaultApi.restoreFromBackup(b.path, st.exists);
				setShowVault(true);
				await refreshStatus();
				showToast(tt('Vault ripristinato: sbloccalo con la password della copia'));
				if (b.workspaces.length || b.memos.length || hasAppData(b)) setTimeout(() => (ui.importPlan = { ...b, vault: false }), 250);
			} catch (e) {
				console.error(e);
				showToast(vaultErrorText(e));
			}
		};
		if (!st.exists) return go();
		askConfirm({
			title: tt('Ripristina il vault'),
			message: tt('Il vault attuale verrà sostituito dalla copia di sicurezza e si bloccherà: per riaprirlo servirà la password master di quella copia. Le voci presenti solo nel vault attuale andranno perse.'),
			label: tt('Sostituisci'),
			danger: true,
			run: go
		});
	}
</script>

<Modal bind:open title={tt('Importa backup')} width={540}>
	{#if plan}
		<div class="space-y-4 text-[13px]">
			<p class="font-medium">{tt('Cosa fare con i dati presenti?')}</p>
			<p class="text-muted">
				{#if sets}{tt('Backup del {date}: {n} set di dati, {tasks} task, {lists} liste, {groups} gruppi, {files} allegati.', {
					date: backupLabel(plan),
					n: plan.counts.datasets,
					tasks: plan.counts.tasks,
					lists: plan.counts.lists,
					groups: plan.counts.groups,
					files: plan.counts.attachments
				})}{:else}{tt('Backup del {date}, senza set di dati.', { date: backupLabel(plan) })}{/if}
				{#if plan.memos.length}{tt('Note: {n}. «Accoda» aggiunge quelle che mancano, «Sovrascrivi» sostituisce quelle attuali.', { n: plan.memos.length })}{/if}
			</p>
			<div class="space-y-2">
				{#if sets || notes}
				<button class="flex w-full items-start gap-3 rounded-xl border border-border p-3 text-left transition-colors hover:border-accent/60 hover:bg-hover" disabled={busy} onclick={() => run(importAppendSets, sets ? tt('Set di dati importati') : tt('Note importate'), false)}>
					<FolderPlus size={18} class="mt-0.5 shrink-0 text-accent" />
					<span><span class="block font-semibold">{sets ? tt('Accoda ai set presenti') : tt('Aggiungi le note che mancano')}</span><span class="text-[12px] text-muted">{!sets ? tt('Le note già presenti non vengono toccate.') : tt('Aggiunge ogni set del backup come set separato, senza toccare i dati esistenti. Se un nome è già in uso viene aggiunto (2), (3)… Li apri poi da Impostazioni → Dati.')}</span></span>
				</button>
				{/if}
				{#if sets || notes || app}
				<button class="flex w-full items-start gap-3 rounded-xl border border-p3/40 p-3 text-left transition-colors hover:bg-p3/10" disabled={busy} onclick={replaceAll}>
					<RefreshCcw size={18} class="mt-0.5 shrink-0 text-p3" />
					<span><span class="block font-semibold">{tt('Sovrascrivi i dati presenti')}</span><span class="text-[12px] text-muted">{!sets ? partialText : tt('Elimina tutti i set attuali e ripristina quelli del backup, con finestre e preferenze.')}</span></span>
				</button>
				{/if}
				{#if plan.vault}
				<button class="flex w-full items-start gap-3 rounded-xl border border-border p-3 text-left transition-colors hover:border-accent/60 hover:bg-hover" disabled={busy} onclick={restoreVault}>
					<KeyRound size={18} class="mt-0.5 shrink-0 text-accent" />
					<span><span class="block font-semibold">{tt('Ripristina le password')}</span><span class="text-[12px] text-muted">{tt('Le altre scelte non le toccano. Se qui c\'è già un vault va prima sbloccato, e verrà sostituito.')}</span></span>
				</button>
				{/if}
			</div>
			<div class="flex justify-end"><button class="btn" onclick={() => (open = false)}>{tt('Annulla')}</button></div>
		</div>
	{/if}
</Modal>
