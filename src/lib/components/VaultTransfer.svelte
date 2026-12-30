<script lang="ts">
	import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
	import { FileUp, FileDown, ShieldAlert, DatabaseBackup, ArchiveRestore } from '@lucide/svelte';
	import Modal from './Modal.svelte';
	import { t } from '../i18n.svelte';
	import { askConfirm, showToast } from '../nav.svelte';
	import { vaultApi, type ImportReport } from '../vault';
	import { vaultErrorText, refreshStatus } from '../vault.svelte';

	let { onclose, onchanged }: { onclose: () => void; onchanged: () => void } = $props();

	let open = $state(true);
	$effect(() => {
		if (!open) onclose();
	});

	let busy = $state(false);
	let error = $state('');
	let report = $state<ImportReport | null>(null);
	let exportPw = $state('');
	let exported = $state<number | null>(null);

	const stamp = () => new Date().toISOString().slice(0, 10);

	async function doImport() {
		error = '';
		report = null;
		const picked = await openDialog({ multiple: false, filters: [{ name: 'CSV', extensions: ['csv', 'txt'] }] });
		if (typeof picked !== 'string') return;
		busy = true;
		try {
			report = await vaultApi.importCsv(picked);
			onchanged();
		} catch (e) {
			error = vaultErrorText(e);
		} finally {
			busy = false;
		}
	}

	async function doExport() {
		error = '';
		exported = null;
		if (!exportPw) return;
		const path = await saveDialog({ defaultPath: `toodly-vault-${stamp()}.csv`, filters: [{ name: 'CSV', extensions: ['csv'] }] });
		if (!path) return;
		busy = true;
		try {
			exported = await vaultApi.exportCsv(path, exportPw);
			exportPw = '';
		} catch (e) {
			error = vaultErrorText(e);
		} finally {
			busy = false;
		}
	}

	async function doBackup() {
		error = '';
		const path = await saveDialog({ defaultPath: `toodly-vault-${stamp()}.vault`, filters: [{ name: 'toodly vault', extensions: ['vault', 'db'] }] });
		if (!path) return;
		busy = true;
		try {
			await vaultApi.backup(path);
			showToast(t('Copia di sicurezza salvata'));
		} catch (e) {
			error = vaultErrorText(e);
		} finally {
			busy = false;
		}
	}

	async function doRestore() {
		error = '';
		const picked = await openDialog({ multiple: false, filters: [{ name: 'toodly vault', extensions: ['vault', 'db'] }] });
		if (typeof picked !== 'string') return;
		open = false;
		askConfirm({
			title: t('Ripristina il vault'),
			message: t('Il vault attuale verrà sostituito dalla copia di sicurezza e si bloccherà: per riaprirlo servirà la password master di quella copia. Le voci presenti solo nel vault attuale andranno perse.'),
			label: t('Sostituisci'),
			danger: true,
			run: async () => {
				try {
					await vaultApi.restore(picked, true);
					await refreshStatus();
					showToast(t('Vault ripristinato: sbloccalo con la password della copia'));
				} catch (e) {
					showToast(vaultErrorText(e));
				}
			}
		});
	}
</script>

<Modal bind:open title={t('Importa, esporta, copia di sicurezza')} width={520}>
	<div class="space-y-6 text-[13px]">
		<section class="space-y-2">
			<h4 class="text-[11.5px] font-semibold tracking-wider text-accent uppercase">{t('Importa da CSV')}</h4>
			<p class="text-[12px] text-muted">{t('Riconosce i file esportati da Bitwarden, Chrome, Edge, Firefox, KeePass e KeePassXC. I gruppi mancanti vengono creati e le voci già presenti non si duplicano.')}</p>
			<button class="btn" disabled={busy} onclick={doImport}><FileUp size={14} />{t('Scegli un file CSV…')}</button>
			{#if report}
				<div class="rounded-lg bg-hover p-3 text-[12.5px]">
					<p class="font-medium">{t('{n} voci importate', { n: report.imported })}</p>
					<p class="text-muted">
						{t('{n} già presenti', { n: report.duplicates })}
						{#if report.groups_created} · {t('{n} gruppi creati', { n: report.groups_created })}{/if}
						{#if report.empty} · {t('{n} righe vuote', { n: report.empty })}{/if}
						{#if report.totp_ignored} · {t('{n} codici TOTP non validi ignorati', { n: report.totp_ignored })}{/if}
					</p>
					<p class="mt-1.5 flex items-start gap-1.5 text-p2"><ShieldAlert size={14} class="mt-0.5 shrink-0" />{t('Il file CSV contiene le password in chiaro: eliminalo ora, anche dal cestino.')}</p>
				</div>
			{/if}
		</section>

		<section class="space-y-2">
			<h4 class="text-[11.5px] font-semibold tracking-wider text-accent uppercase">{t('Esporta in CSV')}</h4>
			<p class="flex items-start gap-1.5 text-[12px] text-p2"><ShieldAlert size={14} class="mt-0.5 shrink-0" />{t('Il file esportato contiene tutte le password in chiaro, leggibili da chiunque lo trovi. Usalo solo per passare a un altro gestore di password e poi eliminalo.')}</p>
			<div class="flex gap-2">
				<input type="password" class="field" autocomplete="off" placeholder={t('Reinserisci la password master')} aria-label={t('Reinserisci la password master')} bind:value={exportPw} />
				<button class="btn shrink-0" disabled={busy || !exportPw} onclick={doExport}><FileDown size={14} />{t('Esporta…')}</button>
			</div>
			{#if exported !== null}<p class="text-[12.5px]">{t('{n} voci esportate', { n: exported })}</p>{/if}
		</section>

		<section class="space-y-2">
			<h4 class="text-[11.5px] font-semibold tracking-wider text-accent uppercase">{t('Copia di sicurezza del vault')}</h4>
			<p class="text-[12px] text-muted">{t('Un file cifrato con la stessa password master: puoi conservarlo dove vuoi, senza rischi. Per averlo insieme agli altri dati, anche in automatico: Impostazioni → Dati → Backup e ripristino.')}</p>
			<div class="flex flex-wrap gap-2">
				<button class="btn" disabled={busy} onclick={doBackup}><DatabaseBackup size={14} />{t('Salva una copia…')}</button>
				<button class="btn" disabled={busy} onclick={doRestore}><ArchiveRestore size={14} />{t('Ripristina da una copia…')}</button>
			</div>
		</section>
		{#if error}<p class="text-[12.5px] text-p3" role="alert">{error}</p>{/if}
	</div>
</Modal>
