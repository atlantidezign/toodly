<script lang="ts">
	import { CheckCheck, CircleCheck, Lock } from '@lucide/svelte';
	import Modal from './Modal.svelte';
	import { t } from '../i18n.svelte';
	import { ui, nav, go, revealTask } from '../nav.svelte';
	import { news, markSeen, newsTitle } from '../news.svelte';
	import { newsKey, type NewsItem } from '../newslogic';
	import { vault } from '../vault.svelte';
	import { openNote } from '../memos.svelte';
	import { listDatasets } from '../datasets';
	import { openWorkspaceDb } from '../db';
	import { formatStamp } from '../dates';

	const MAX_ROWS = 200;
	const SECTIONS = [
		{ kind: 'task', label: 'Todo' },
		{ kind: 'vault', label: 'Password' },
		{ kind: 'memo', label: 'Note' }
	] as const;

	// l'elenco resta fermo finché la finestra è aperta, anche se intanto le voci vengono segnate come viste
	let shown = $state<NewsItem[]>([]);
	let sets = $state<Record<string, string>>({});
	/** titoli dei task degli altri set, letti dai rispettivi database */
	let others = $state<Record<string, string>>({});

	$effect(() => {
		if (!ui.newsOpen) {
			shown = [];
			return;
		}
		const have = new Set(shown.map(newsKey));
		const fresh = news.items.filter((i) => !have.has(newsKey(i)));
		if (fresh.length) shown = [...fresh].sort((a, b) => b.at.localeCompare(a.at)).concat(shown);
	});
	$effect(() => {
		if (ui.newsOpen) void loadOthers(news.items.filter((i) => i.kind === 'task' && i.store !== ui.datasetId));
	});

	async function loadOthers(items: NewsItem[]) {
		if (!items.length) return;
		sets = Object.fromEntries((await listDatasets().catch(() => [])).map((d) => [d.id, d.name]));
		for (const id of new Set(items.map((i) => i.store))) {
			try {
				const ids = items.filter((i) => i.store === id).slice(0, MAX_ROWS).map((i) => i.id);
				const db = await openWorkspaceDb(id);
				const rows = await db.select<{ id: string; title: string }[]>(`SELECT id, title FROM tasks WHERE id IN (${ids.map((_, n) => '$' + (n + 1)).join(',')})`, ids);
				others = { ...others, ...Object.fromEntries(rows.map((r) => [r.id, r.title])) };
			} catch (e) {
				console.error(e);
			}
		}
	}

	const title = (i: NewsItem) => newsTitle(i) ?? (i.kind === 'task' && i.store !== ui.datasetId ? (others[i.id] ?? null) : null);
	const locked = $derived(!vault.status?.unlocked);

	/** Chiudere la finestra vale come averle viste, tranne le password di cui non si è potuto leggere il nome. */
	function close() {
		markSeen(shown.filter((i) => i.kind !== 'vault' || !locked));
		ui.newsOpen = false;
	}
	function open(i: NewsItem) {
		close();
		if (i.kind === 'memo') {
			go({ scope: 'notes' });
			openNote(i.id);
		} else if (i.kind === 'vault') {
			vault.openId = i.id;
			go({ scope: 'vault' });
		} else {
			if (nav.scope === 'vault' || nav.scope === 'notes') go({ scope: 'all' });
			void revealTask(i.id, true);
		}
	}
	function all() {
		markSeen(news.items);
		ui.newsOpen = false;
	}
</script>

<Modal bind:open={() => ui.newsOpen, (v) => (v ? (ui.newsOpen = true) : close())} title={t('Novità dalla sincronizzazione')} width={520}>
	{#if !shown.length}
		<p class="py-6 text-center text-[13px] text-muted">{t('Nessuna novità: hai già visto tutto.')}</p>
	{:else}
		{#each SECTIONS as s (s.kind)}
			{@const list = shown.filter((i) => i.kind === s.kind)}
			{#if list.length}
				<h4 class="mt-1 mb-1 text-[11.5px] font-semibold tracking-wider text-accent uppercase">{t(s.label)} <span class="text-muted tabular-nums">{list.length}</span></h4>
				{#if s.kind === 'vault' && locked}
					<button class="mb-3 flex min-h-11 w-full items-center gap-2.5 rounded-lg px-2 text-left hover:bg-hover" onclick={() => { ui.newsOpen = false; markSeen(shown.filter((i) => i.kind !== 'vault')); go({ scope: 'vault' }); }}>
						<Lock size={15} class="shrink-0 text-muted" />
						<span class="flex-1 text-[13px]">{t('Sblocca il vault per vedere quali.')}</span>
					</button>
				{:else}
					<ul class="mb-3">
						{#each list.slice(0, MAX_ROWS) as i (newsKey(i))}
							{@const name = title(i)}
							{@const here = i.kind !== 'task' || i.store === ui.datasetId}
							<li>
								<button class="flex min-h-10 w-full items-center gap-2.5 rounded-lg px-2 py-1 text-left enabled:hover:bg-hover" disabled={!here || !name} onclick={() => open(i)}>
									<span class="shrink-0 rounded-full px-2 py-0.5 text-[11px] font-medium {i.what === 'new' ? 'bg-accent text-white' : 'bg-accent/15 text-accent'}">{i.what === 'new' ? t('Nuovo') : t('Modificato')}</span>
									<span class="min-w-0 flex-1">
										<span class="block truncate">{name ?? '…'}</span>
										{#if !here && sets[i.store]}<span class="block truncate text-[11.5px] text-muted">{t('Set di dati')}: {sets[i.store]}</span>{/if}
									</span>
									<span class="shrink-0 text-[11.5px] text-muted tabular-nums">{formatStamp(i.at)}</span>
								</button>
							</li>
						{/each}
					</ul>
					{#if list.length > MAX_ROWS}<p class="mb-3 px-2 text-[12px] text-muted">{t('…e altri {n}', { n: list.length - MAX_ROWS })}</p>{/if}
				{/if}
			{/if}
		{/each}
		<div class="flex justify-end gap-2 pt-1">
			{#if locked && shown.some((i) => i.kind === 'vault')}<button class="btn" onclick={all}><CheckCheck size={14} />{t('Segna tutto come visto')}</button>{/if}
			<button class="btn btn-primary" onclick={close}><CircleCheck size={14} />{t('Ho visto')}</button>
		</div>
	{/if}
</Modal>
