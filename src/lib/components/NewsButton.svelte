<script lang="ts">
	import { Bell } from '@lucide/svelte';
	import { t } from '../i18n.svelte';
	import { ui } from '../nav.svelte';
	import { news } from '../news.svelte';

	// compare solo quando c'è qualcosa da vedere
	let { mobile = false }: { mobile?: boolean } = $props();
	const n = $derived(news.items.length);
	const label = $derived(t('Novità dalla sincronizzazione') + ': ' + n);
</script>

{#if n}
	<button class="icon-btn relative {mobile ? 'size-11' : ''}" title={label} aria-label={label} onclick={() => (ui.newsOpen = true)}>
		<Bell size={mobile ? 20 : 16} />
		<span class="absolute grid h-4 min-w-4 place-items-center rounded-full bg-accent px-1 text-[10px] leading-none font-semibold text-white tabular-nums {mobile ? 'top-1 right-0.5' : '-top-1 -right-1'}" aria-hidden="true">{n > 99 ? '99+' : n}</span>
	</button>
{/if}
