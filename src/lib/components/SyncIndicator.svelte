<script lang="ts">
	import { Smartphone } from '@lucide/svelte';
	import { t, locale } from '../i18n.svelte';
	import { ui } from '../nav.svelte';
	import { sync } from '../sync.svelte';
	import { latestPeer, seenRecently, since } from '../syncstatus';

	// PC: stato dei dispositivi abbinati. Non c'è un collegamento sempre aperto: si mostra l'ultimo contatto.
	let now = $state(Date.now());
	$effect(() => {
		void sync.peerTick;
		now = Date.now();
		const every = setInterval(() => (now = Date.now()), 20_000);
		return () => clearInterval(every);
	});

	const peer = $derived(latestPeer(sync.peers));
	const recent = $derived(sync.serverOn && !!peer && seenRecently(peer.last_seen, now));
	const when = $derived.by(() => {
		if (!sync.serverOn) return t('sincronizzazione spenta');
		const s = since(peer?.last_seen ?? null, now);
		if (s.unit === 'never') return t('mai collegato');
		if (s.unit === 'now') return t('adesso');
		if (s.unit === 'min') return t('{n} min fa', { n: s.n });
		if (s.unit === 'hour') return t('{n} h fa', { n: s.n });
		return new Date(peer!.last_seen!).toLocaleDateString(locale());
	});
	function open() {
		ui.settingsSection = 'sync';
		ui.settingsOpen = true;
	}
</script>

{#if peer}
	<button class="flex h-8 w-full items-center gap-2 border-t border-border px-4 text-left text-[12px] text-muted transition-colors hover:bg-hover" title={t('Ultimo contatto con «{n}». Clic: sincronizzazione.', { n: peer.name })} onclick={open}>
		<Smartphone size={14} class="shrink-0" />
		<span class="size-2 shrink-0 rounded-full {recent ? 'bg-emerald-500' : 'bg-faint'}" aria-hidden="true"></span>
		<span class="min-w-0 flex-1 truncate">{peer.name}{sync.peers.length > 1 ? ` +${sync.peers.length - 1}` : ''}</span>
		<span class="shrink-0 tabular-nums">{when}</span>
	</button>
{/if}
