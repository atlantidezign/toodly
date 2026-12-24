<script lang="ts">
	/** Una nota (o la sua miniatura) in sola lettura: testo formattato e disegni. */
	import { renderMarkdown } from '../../markdown';
	import { strokePath, type DrawPart, type Part } from '../../memodoc';

	let { parts }: { parts: (Part | { t: 'img'; src: string })[] } = $props();
	const width = (d: DrawPart) => d.w;
</script>

<div class="pointer-events-none" inert>
	{#each parts as p, i (i)}
		{#if p.t === 'md'}
			<div class="md">{@html renderMarkdown(p.md)}</div>
		{:else if p.t === 'img'}
			<img src={p.src} alt="" class="max-h-40 rounded" />
		{:else}
			<svg viewBox="0 0 {width(p)} {p.h}" class="my-1 block w-full text-fg" style="max-width:{p.w}px" fill="none" stroke-linecap="round" stroke-linejoin="round">
				{#each p.s as s, j (j)}
					<path d={strokePath(s)} stroke={s.c === 'ink' ? 'currentColor' : s.c} stroke-width={s.w} opacity={s.h ? 0.35 : 1} />
				{/each}
			</svg>
		{/if}
	{/each}
</div>
