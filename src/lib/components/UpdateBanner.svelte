<script lang="ts">
	import { onMount } from 'svelte';
	import { t } from '../i18n.svelte';
	import { updates, startUpdateProgress } from '../updates.svelte';

	onMount(startUpdateProgress);
</script>

{#if updates.busy}
	<div class="fixed bottom-4 right-4 z-[100] w-72 rounded-lg border border-border bg-panel p-3 text-[12.5px] shadow-lg" role="status">
		<div class="mb-2 font-medium">
			{updates.busy === 'installing' ? t('Installazione in corso: toodly si riavvia…') : t("Scaricamento dell'aggiornamento…")}
			{#if updates.busy === 'downloading' && updates.percent !== null}{updates.percent}%{/if}
		</div>
		<div class="h-1.5 overflow-hidden rounded-full bg-hover">
			<div class="h-full bg-accent transition-[width]" style="width: {updates.busy === 'installing' ? 100 : (updates.percent ?? 0)}%"></div>
		</div>
	</div>
{/if}
