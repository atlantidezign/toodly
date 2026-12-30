<script lang="ts">
	import { Download, RefreshCw } from '@lucide/svelte';
	import { t } from '../i18n.svelte';
	import { openExternal } from '../windowing';
	import { updates, checkForUpdates, installUpdate, updateStatusText } from '../updates.svelte';

	const version = typeof __APP_VERSION__ !== 'undefined' ? __APP_VERSION__ : '';
	const found = $derived(updates.result?.status === 'available' ? updates.result : null);
</script>

<div class="flex w-full items-center gap-3">
	<div class="flex-1">
		<div class="font-medium">{t('Aggiornamenti')}</div>
		<div class="text-[12px] text-muted">{t('Versione')} {version}. {t('toodly controlla su GitHub solo quando premi il tasto.')}</div>
	</div>
	<button class="btn" disabled={updates.checking || !!updates.busy} onclick={checkForUpdates}>
		<RefreshCw size={14} class={updates.checking ? 'animate-spin' : ''} />{updates.checking ? t('Controllo…') : t('Controlla')}
	</button>
</div>
{#if updates.result}
	<div class="flex w-full items-center gap-3" role="status">
		<div class="flex-1 text-[12.5px] {found ? 'font-medium' : 'text-muted'}">{updateStatusText(updates.result)}</div>
		{#if found}
			{#if !found.blocker}
				<button class="btn btn-primary" disabled={!!updates.busy} onclick={installUpdate}><Download size={14} />{t('Installa e riavvia')}</button>
			{:else}
				<button class="btn" onclick={() => openExternal(found.url!)}><Download size={14} />{t('Scarica')}</button>
			{/if}
		{/if}
	</div>
	{#if found?.blocker}
		<p class="text-[12px] text-muted">
			{found.blocker === 'LINUX_PACKAGE'
				? t("Su Linux l'installazione dall'app funziona solo con l'AppImage.")
				: t('Questa copia non può installare gli aggiornamenti da sé: scarica il nuovo installer.')}
		</p>
	{/if}
{/if}
{#if updates.failure}<p class="text-[12px] text-p3" role="alert">{updates.failure}</p>{/if}
