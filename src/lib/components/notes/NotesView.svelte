<script lang="ts">
	import { Plus, Search, X, Rows3, LayoutGrid, Trash2, ArrowLeft, ArchiveRestore } from '@lucide/svelte';
	import { t, locale } from '../../i18n.svelte';
	import { askConfirm } from '../../nav.svelte';
	import { notes, loadNotes, newNote, openNote, askTrash, trashNote, noteTitle, setNoteSort, setNoteView } from '../../memos.svelte';
	import { memoApi } from '../../memos';
	import { sortNotes, matchesQuery, type MemoSort } from '../../memodoc';
	import { isNews } from '../../news.svelte';
	import { isMobile } from '../../platform';
	import { formatStamp } from '../../dates';
	import NoteCard from './NoteCard.svelte';

	let query = $state('');
	let showTrash = $state(false);
	$effect(() => void loadNotes());

	const found = $derived(
		sortNotes(
			notes.list.filter((n) => !query.trim() || matchesQuery(n.title, n.text, query)),
			notes.sort,
			noteTitle,
			locale()
		)
	);
	const groups = $derived.by(() => {
		const pinned = found.filter((n) => n.pinned);
		const rest = found.filter((n) => !n.pinned);
		return pinned.length
			? [{ key: 'pin', label: t('Fissate'), list: pinned }, ...(rest.length ? [{ key: 'rest', label: t('Altre'), list: rest }] : [])]
			: [{ key: 'all', label: '', list: rest }];
	});
	const grid = $derived(notes.view === 'grid' && !isMobile);

	function purge(id: string) {
		askConfirm({ title: t('Eliminare definitivamente?'), message: t('La nota non si potrà più recuperare.'), label: t('Elimina'), danger: true, run: async () => void (await memoApi.purge(id)) });
	}
	function emptyTrash() {
		askConfirm({
			title: t('Svuotare il cestino?'),
			message: t('Le note nel cestino non si potranno più recuperare.'),
			label: t('Svuota'),
			danger: true,
			run: async () => {
				for (const n of notes.trash) await memoApi.purge(n.id);
			}
		});
	}
</script>

<div class="flex h-full min-h-0 flex-col">
	<div class="flex shrink-0 flex-wrap items-center gap-2 border-b border-border px-3 py-2">
		{#if showTrash}
			<button class="btn" onclick={() => (showTrash = false)}><ArrowLeft size={14} />{t('Note')}</button>
			<span class="min-w-0 flex-1 text-[12.5px] text-muted">{t('Nel cestino le note restano 30 giorni.')}</span>
			{#if notes.trash.length}<button class="btn" onclick={emptyTrash}><Trash2 size={14} />{t('Svuota')}</button>{/if}
		{:else}
			{#if !isMobile}<button class="btn btn-primary" onclick={() => newNote()}><Plus size={14} />{t('Nuova nota')}</button>{/if}
			<div class="relative min-w-36 flex-1">
				<Search size={14} class="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-faint" />
				<input class="field !pr-8 !pl-8" bind:value={query} placeholder={t('Cerca nelle note')} aria-label={t('Cerca nelle note')} />
				{#if query}<button class="icon-btn absolute top-px right-0.5" aria-label={t('Pulisci')} onclick={() => (query = '')}><X size={13} /></button>{/if}
			</div>
			<select class="field !w-auto" aria-label={t('Ordina')} value={notes.sort} onchange={(e) => setNoteSort(e.currentTarget.value as MemoSort)}>
				<option value="d-">{t('Più recenti')}</option>
				<option value="d+">{t('Meno recenti')}</option>
				<option value="t+">{t('Titolo A-Z')}</option>
				<option value="t-">{t('Titolo Z-A')}</option>
			</select>
			{#if !isMobile}
				<div class="flex">
					<button class="icon-btn {notes.view === 'rows' ? 'bg-hover !text-fg' : ''}" aria-label={t('Righe')} title={t('Righe')} aria-pressed={notes.view === 'rows'} onclick={() => setNoteView('rows')}><Rows3 size={16} /></button>
					<button class="icon-btn {notes.view === 'grid' ? 'bg-hover !text-fg' : ''}" aria-label={t('Griglia')} title={t('Griglia')} aria-pressed={notes.view === 'grid'} onclick={() => setNoteView('grid')}><LayoutGrid size={16} /></button>
				</div>
			{/if}
			<button class="icon-btn relative" aria-label={t('Cestino')} title={t('Cestino')} onclick={() => (showTrash = true)}><Trash2 size={16} /></button>
		{/if}
	</div>

	<div class="min-h-0 flex-1 overflow-y-auto px-3 py-3 {isMobile ? 'pb-24' : ''}">
		<div class="@container">
			{#if showTrash}
				{#if !notes.trash.length}<p class="py-10 text-center text-muted">{t('Il cestino è vuoto.')}</p>{/if}
				<ul class="space-y-2">
					{#each notes.trash as n (n.id)}
						<li class="flex items-center gap-2 rounded-xl border border-border bg-elev p-2.5">
							<span class="min-w-0 flex-1">
								<span class="block truncate font-medium">{noteTitle(n)}</span>
								<span class="block text-[11.5px] text-faint">{formatStamp(n.deleted_at)}</span>
							</span>
							<button class="btn" onclick={() => memoApi.restore(n.id)}><ArchiveRestore size={14} />{t('Ripristina')}</button>
							<button class="icon-btn" aria-label={t('Elimina definitivamente')} title={t('Elimina definitivamente')} onclick={() => purge(n.id)}><Trash2 size={15} /></button>
						</li>
					{/each}
				</ul>
			{:else if !found.length && notes.loaded}
				<p class="py-10 text-center text-muted">{query.trim() ? t('Nessuna nota contiene «{q}».', { q: query.trim() }) : t('Nessuna nota. Creane una con «Nuova nota».')}</p>
			{:else}
				{#each groups as g (g.key)}
					{#if g.label}<h3 class="mt-1 mb-1.5 text-[11.5px] font-semibold tracking-wider text-muted uppercase">{g.label}</h3>{/if}
					<div class="mb-3 grid gap-2 {grid ? 'grid-cols-[repeat(auto-fill,minmax(230px,1fr))]' : 'grid-cols-1 @min-[1100px]:grid-cols-2'}">
						{#each g.list as n (n.id)}
							<NoteCard note={n} {query} {grid} news={isNews('memo', n.id)} onopen={() => openNote(n.id)} ondelete={() => askTrash(() => trashNote(n.id))} />
						{/each}
					</div>
				{/each}
			{/if}
		</div>
	</div>

	{#if isMobile && !showTrash}
		<button class="btn-primary fixed right-5 z-30 grid size-14 place-items-center rounded-full shadow-pop" style="bottom: calc(1.25rem + env(safe-area-inset-bottom))" aria-label={t('Nuova nota')} onclick={() => newNote()}><Plus size={26} /></button>
	{/if}
</div>
