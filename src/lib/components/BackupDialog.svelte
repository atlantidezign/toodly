<script lang="ts">
	import { untrack } from 'svelte';
	import { FolderOpen, Play, Download, Upload } from '@lucide/svelte';
	import { open as pickDir } from '@tauri-apps/plugin-dialog';
	import Select from './Select.svelte';
	import Modal from './Modal.svelte';
	import { autoBackup, loadAutoBackup, setAutoMode, setAutoDir, setAutoKeep, runAutoBackup, type AutoMode } from '../autobackup.svelte';
	import { exportParts, pickAndReadBackup, backupErrorText } from '../backup';
	import { BACKUP_PARTS, type BackupPart } from '../backupparts';
	import { uiprefs, setBackupPart, backupSelection } from '../uiprefs.svelte';
	import { vaultApi } from '../vault';
	import { showToast, ui } from '../nav.svelte';
	import { t as tt, locale } from '../i18n.svelte';

	let open = $state(false);
	let busy = $state(false);
	let noVault = $state(false);

	$effect(() => {
		if (!ui.backupOpen) return;
		untrack(() => {
			open = true;
			loadAutoBackup();
			vaultApi.status().then((s) => (noVault = !s.exists)).catch(() => {});
		});
	});

	$effect(() => {
		if (!open) ui.backupOpen = false;
	});

	const TEXTS: Record<BackupPart, { label: string; hint: string }> = $derived({
		todo: { label: tt('Dati dei todo'), hint: tt('Tutti i set di dati, con task, liste, gruppi e allegati.') },
		vault: { label: tt('Password'), hint: noVault ? tt('Non c\'è ancora un vault su questo computer.') : tt('Una copia cifrata del vault: per riaprirla serve la password master. Funziona anche a vault bloccato.') },
		notes: { label: tt('Note'), hint: tt('Testi, immagini e disegni, cestino compreso.') },
		app: { label: tt('Dati dell\'app'), hint: tt('Finestre, preferenze (anche avvio con il sistema e backup automatico) e modelli dei task. Non gli abbinamenti della sincronizzazione.') }
	});
	const selected = $derived(backupSelection());

	async function run(parts: readonly BackupPart[]) {
		busy = true;
		try {
			const r = await exportParts(parts);
			if (r) showToast(tt('Backup completato: {what}', { what: r.parts.map((p) => TEXTS[p].label).join(', ') }));
		} catch (e) {
			console.error(e);
			showToast(tt('Backup non riuscito: {e}', { e: backupErrorText(e) }));
		} finally {
			busy = false;
		}
	}

	/** Il ripristino è lo stesso di «Importa da zip» in Dati. */
	async function restore() {
		busy = true;
		try {
			const b = await pickAndReadBackup();
			if (b) {
				open = false;
				ui.importPlan = b;
			}
		} catch (e) {
			console.error(e);
			showToast(tt('File non valido: {e}', { e: backupErrorText(e) }));
		} finally {
			busy = false;
		}
	}

	const modeOptions = $derived([
		{ value: 'off', label: tt('Disattivato') },
		{ value: 'daily', label: tt('Ogni giorno') },
		{ value: 'weekly', label: tt('Ogni settimana') }
	]);
	const keepOptions = [3, 7, 14, 30].map((n) => ({ value: String(n), label: String(n) }));
	async function chooseDir() {
		try {
			const d = await pickDir({ directory: true, multiple: false, title: tt('Cartella dei backup automatici') });
			if (typeof d === 'string' && d) setAutoDir(d);
		} catch (e) {
			console.error(e);
		}
	}
	async function autoNow() {
		const ok = await runAutoBackup(true);
		showToast(ok ? tt('Backup completato') : tt('Backup non riuscito'));
	}
	const lastText = $derived(autoBackup.last ? new Date(autoBackup.last).toLocaleString(locale()) : tt('mai'));
</script>

<Modal bind:open title={tt('Backup')} width={520}>
	<div class="space-y-3 text-[13px]">
		<p class="text-[12px] text-muted">{tt('Scegli cosa salvare: vale per il backup dei selezionati e per quello automatico.')}</p>
		{#each BACKUP_PARTS as part (part)}
			<div class="flex items-center gap-3">
				<label class="flex flex-1 cursor-pointer items-start gap-2.5">
					<input type="checkbox" class="mt-0.5 size-3.5 shrink-0 accent-[var(--accent)]" checked={!uiprefs.backupOff.includes(part)} onchange={(e) => setBackupPart(part, e.currentTarget.checked)} />
					<span>
						<span class="block font-medium">{TEXTS[part].label}</span>
						<span class="block text-[12px] text-muted">{TEXTS[part].hint}</span>
					</span>
				</label>
				<button class="btn shrink-0" disabled={busy || (part === 'vault' && noVault)} aria-label={tt('Esegui ora: {what}', { what: TEXTS[part].label })} onclick={() => run([part])}><Play size={14} />{tt('Esegui ora')}</button>
			</div>
		{/each}
		<button class="btn btn-primary w-full justify-center" disabled={busy || !selected.length} onclick={() => run(selected)}><Download size={14} />{tt('Esegui ora il backup dei selezionati')}</button>

		<button class="btn w-full justify-center" disabled={busy} onclick={restore}><Upload size={14} />{tt('Ripristina da zip…')}</button>

		<div class="pt-2">
			<div class="font-medium">{tt('Backup automatico')}</div>
			<p class="mb-3 text-[12px] text-muted">{tt('Salva periodicamente ciò che è selezionato qui sopra nella cartella scelta (finché toodly è in esecuzione) e conserva solo gli ultimi.')}</p>
			{#if autoBackup.missingDir}<p class="mb-3 text-[12px] text-p2">{tt('La cartella del backup ripristinato ({dir}) non esiste su questo computer: scegline una.', { dir: autoBackup.missingDir })}</p>{/if}
			<div class="grid grid-cols-[130px_1fr] items-center gap-x-3 gap-y-2.5">
				<span class="text-muted">{tt('Frequenza')}</span>
				<div class="w-44"><Select value={autoBackup.mode} options={modeOptions} onchange={(v) => setAutoMode(v as AutoMode)} /></div>
				<span class="text-muted">{tt('Cartella')}</span>
				<div class="flex min-w-0 items-center gap-2">
					<button class="btn shrink-0" onclick={chooseDir}><FolderOpen size={14} />{tt('Scegli…')}</button>
					<span class="min-w-0 truncate text-[12px] {autoBackup.dir ? '' : 'text-faint'}" title={autoBackup.dir}>{autoBackup.dir || tt('Nessuna cartella')}</span>
				</div>
				<span class="text-muted">{tt('Backup da conservare')}</span>
				<div class="w-24"><Select value={String(autoBackup.keep)} options={keepOptions} onchange={(v) => setAutoKeep(Number(v))} /></div>
			</div>
			<div class="mt-3 flex flex-wrap items-center gap-3">
				<button class="btn" disabled={!autoBackup.dir || autoBackup.running || !selected.length} onclick={autoNow}><Play size={14} />{tt('Esegui ora')}</button>
				<span class="text-[12px] text-muted">{tt('Ultimo backup: {when}', { when: lastText })}</span>
			</div>
			{#if !selected.length && autoBackup.mode !== 'off'}<p class="mt-2 text-[12px] text-p2">{tt('Niente è selezionato: il backup automatico non parte.')}</p>{/if}
			{#if autoBackup.error}<p class="mt-2 text-[12px] text-p3">{autoBackup.error}</p>{/if}
		</div>
	</div>
</Modal>
