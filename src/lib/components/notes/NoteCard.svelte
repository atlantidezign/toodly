<script lang="ts">
	import { Pin, Trash2, TriangleAlert } from '@lucide/svelte';
	import { t } from '../../i18n.svelte';
	import { parsePreview, snippet, type Part } from '../../memodoc';
	import type { MemoHead } from '../../memos';
	import { memoIcon } from '../../memoicons';
	import { noteTitle } from '../../memos.svelte';
	import { formatStamp } from '../../dates';
	import NotePreview from './NotePreview.svelte';

	let { note, query = '', grid = false, news = false, onopen, ondelete }: { note: MemoHead; query?: string; grid?: boolean; news?: boolean; onopen: () => void; ondelete: () => void } = $props();

	const Icon = $derived(memoIcon(note.icon));
	const thumb = $derived.by(() => {
		const p = parsePreview(note.preview);
		const out: (Part | { t: 'img'; src: string })[] = [];
		if (p.img) out.push({ t: 'img', src: p.img });
		if (p.md) out.push({ t: 'md', id: 'm', md: p.md });
		if (p.d) out.push({ t: 'draw', id: 'd', ...p.d });
		return out;
	});
</script>

<div class="relative min-w-0">
<button class="flex h-full w-full min-w-0 gap-3 rounded-xl border border-border bg-elev p-2.5 text-left transition-colors hover:border-accent/60 {grid ? 'flex-col' : 'items-stretch'}" onclick={onopen}>
	<div class="relative shrink-0 overflow-hidden rounded-lg border border-border bg-panel {grid ? 'h-32 w-full' : 'h-[72px] w-[88px]'}" aria-hidden="true">
		<!-- la miniatura è la nota vera, rimpicciolita -->
		<div class="absolute top-0 left-0 origin-top-left p-2 {grid ? 'w-[167%] scale-[0.6]' : 'w-[360px] scale-[0.245]'}">
			<NotePreview parts={thumb} />
		</div>
	</div>
	<div class="flex min-w-0 flex-1 flex-col justify-center gap-0.5">
		<div class="flex min-w-0 items-center gap-1.5">
			<span class="shrink-0" style="color:{note.color || 'var(--accent)'}"><Icon size={16} /></span>
			<span class="truncate font-semibold">{noteTitle(note)}</span>
			{#if news}<span class="size-2 shrink-0 rounded-full bg-accent" title={t('Novità dalla sincronizzazione')}></span>{/if}
			{#if note.pinned}<Pin size={13} class="ml-auto shrink-0 text-muted" />{/if}
		</div>
		{#if note.text}<div class="line-clamp-2 text-[12.5px] break-words text-muted">{snippet(note.text, query)}</div>{/if}
		<div class="flex items-center gap-2 pr-9 text-[11.5px] text-faint">
			<span class="tabular-nums">{formatStamp(note.modified_at)}</span>
			{#if note.conflict}<span class="flex items-center gap-1 rounded-full bg-p2/15 px-1.5 font-medium text-p2"><TriangleAlert size={11} />{t('da scegliere')}</span>{/if}
		</div>
	</div>
</button>
	<button class="icon-btn absolute right-1.5 bottom-1.5 opacity-70 hover:!text-p3 hover:opacity-100" aria-label={t('Sposta nel cestino')} title={t('Sposta nel cestino')} onclick={ondelete}><Trash2 size={15} /></button>
</div>
