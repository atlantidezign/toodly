<script lang="ts">
	/** La nota aperta: finestra grande (a tutto schermo sul telefono), salvataggio automatico. */
	import { onMount, tick, untrack } from 'svelte';
	import { Dialog, DropdownMenu } from 'bits-ui';
	import { save as saveDialog } from '@tauri-apps/plugin-dialog';
	import { invoke } from '@tauri-apps/api/core';
	import { listen } from '@tauri-apps/api/event';
	import type { Editor } from '@tiptap/core';
	import { X, ArrowLeft, Pin, PinOff, Maximize2, Minimize2, EllipsisVertical, Copy, FileDown, ImageDown, ListTodo, Trash2, Type, Signature, Undo2, Redo2, Pen, Highlighter, Eraser, Bold, Italic, Heading2, List, ListChecks, Quote, Code, ImagePlus, TriangleAlert, SquarePlus } from '@lucide/svelte';
	import { t } from '../../i18n.svelte';
	import { showToast, ui, go, revealTask } from '../../nav.svelte';
	import { store } from '../../store.svelte';
	import { memoApi, type MemoFull, type Memo } from '../../memos';
	import { notes, noteTitle, trashNote, askTrash } from '../../memos.svelte';
	import { parseBody, serializeBody, bodyText, makePreview, firstImage, isEmptyNote, textPart, partId, toMarkdown, textOnlyMarkdown, type Part, type DrawPart, type TextPart, type Stroke } from '../../memodoc';
	import { drawingPng } from '../../memocanvas';
	import { thumbnail } from '../../images';
	import { MEMO_ICONS, MEMO_COLORS, memoIcon } from '../../memoicons';
	import { formatStamp } from '../../dates';
	import { isMobile } from '../../platform';
	import { seenMemos } from '../../news.svelte';
	import { syncAll, sync } from '../../sync.svelte';
	import TextBlock from './TextBlock.svelte';
	import DrawBlock, { type Tool } from './DrawBlock.svelte';
	import NotePreview from './NotePreview.svelte';

	const { id, isNew, seed } = untrack(() => notes.open!);

	const INKS = ['ink', '#e5484d', '#2f7df6', '#12a150', '#e08a00', '#9250ea'];
	const WIDTHS = [1.8, 3, 6];

	let loading = $state(true);
	let title = $state('');
	let icon = $state('note');
	let color = $state(MEMO_COLORS[0]);
	let pinned = $state(false);
	let modified = $state('');
	/** non reattivi nel profondo: i tratti si aggiornano a mano (sono migliaia di punti) */
	let parts = $state.raw<Part[]>([]);
	/** cambia quando il contenuto arriva da fuori: gli editor si ricreano */
	let revision = $state(0);
	let conflict = $state<MemoFull['conflict']>(null);
	let comparing = $state(false);
	let full = $state(false);
	let picker = $state(false);
	let activeId = $state('');
	let tool = $state<Tool>({ kind: 'pen', ink: 'ink', width: 3 });
	let marks = $state(0);
	let scroller = $state<HTMLElement>();
	const textRefs: Record<string, ReturnType<typeof TextBlock> | undefined> = $state({});
	let editor: Editor | undefined;

	let base = '';
	let exists = !isNew;
	let dirty = false;
	let changedSomething = false;
	let closed = false;
	let timer: ReturnType<typeof setTimeout> | undefined;
	let chain: Promise<void> = Promise.resolve();

	const Icon = $derived(memoIcon(icon));
	const active = $derived(parts.find((p) => p.id === activeId));
	const drawing = $derived(active?.t === 'draw');
	const hasDrawing = $derived(parts.some((p) => p.t === 'draw'));

	function fill(m: Memo) {
		title = m.title;
		icon = m.icon || 'note';
		color = m.color || MEMO_COLORS[0];
		pinned = m.pinned;
		modified = m.modified_at;
		base = m.ver;
		parts = parseBody(m.body);
		activeId = '';
		editor = undefined;
		history = [];
		future = [];
		revision++;
	}

	onMount(() => {
		void (async () => {
			if (isNew) {
				title = seed.title ?? '';
				parts = [textPart(seed.md ?? '')];
				loading = false;
				if (seed.md || seed.title) changed();
				await tick();
				textRefs[parts[0].id]?.focus();
				return;
			}
			const m = await memoApi.get(id);
			if (!m) return close();
			fill(m);
			conflict = m.conflict;
			comparing = !!m.conflict;
			loading = false;
			seenMemos([id]);
		})();
		const hidden = () => document.visibilityState === 'hidden' && void flush();
		document.addEventListener('visibilitychange', hidden);
		// sul PC: chiudendo la finestra o uscendo dal tray, il backend aspetta che la nota sia salvata
		void memoApi.editing(true).catch(() => {});
		const unflush = listen('memo-flush', () => void flush()).catch(() => undefined);
		return () => {
			void unflush.then((un) => un?.());
			// se al suo posto ne è stata aperta un'altra, la finestra ha ancora una nota
			if (!notes.open) void memoApi.editing(false).catch(() => {});
			document.removeEventListener('visibilitychange', hidden);
			// sostituita da un'altra nota (es. una condivisione in arrivo): non si perde quello scritto
			if (!closed) void flush();
		};
	});

	// l'archivio è cambiato (sincronizzazione o un'altra finestra): se non sto scrivendo, rileggo
	$effect(() => {
		notes.tick;
		untrack(() => {
			if (loading || !exists || closed) return;
			chain = chain.then(async () => {
				const m = await memoApi.get(id);
				if (closed) return;
				if (!m || m.deleted_at) {
					if (!dirty) {
						showToast(t('La nota è stata eliminata'));
						finish();
					}
					return;
				}
				if (m.ver !== base && !dirty) fill(m);
				if (m.conflict && !conflict) comparing = true;
				conflict = m.conflict;
				if (!conflict) comparing = false;
				seenMemos([id]);
			});
		});
	});

	function changed() {
		dirty = true;
		changedSomething = true;
		clearTimeout(timer);
		timer = setTimeout(() => void flush(), 700);
	}

	async function write() {
		if (!dirty) return;
		const list = $state.snapshot({ title, icon, color, pinned });
		if (!exists && isEmptyNote(list.title, parts)) return;
		dirty = false;
		try {
			const img = firstImage(parts);
			const body = serializeBody(parts);
			const text = bodyText(parts);
			const preview = JSON.stringify(makePreview(parts, img ? await thumbnail(img) : null));
			const r = await memoApi.save({ id, ...list, body, text, preview, base });
			base = r.ver;
			exists = true;
			if (r.changed) modified = new Date().toISOString();
			if (r.conflict) {
				conflict = (await memoApi.get(id))?.conflict ?? null;
				comparing = !!conflict;
			}
		} catch (e) {
			dirty = true;
			console.error(e);
			showToast(t('Salvataggio della nota non riuscito'));
		}
	}
	/** Salva subito quello che c'è in sospeso (un salvataggio alla volta). */
	function flush() {
		clearTimeout(timer);
		chain = chain.then(write);
		return chain;
	}

	function finish() {
		closed = true;
		clearTimeout(timer);
		notes.open = null;
		// sul telefono le modifiche partono subito verso il PC
		if (isMobile && changedSomething && sync.remotes > 0) void syncAll(false);
	}
	async function close() {
		if (closed) return;
		await flush();
		if (dirty) return; // salvataggio non riuscito: la nota resta aperta
		// una nota nuova svuotata del tutto non resta in giro
		if (isNew && exists && isEmptyNote(title, parts)) {
			await memoApi.trash(id);
			await memoApi.purge(id);
		}
		finish();
	}

	// ---------- blocchi ----------

	type Step = { id: string; s: Stroke[]; w: number; h: number } | { removed: DrawPart; at: number };
	let history = $state.raw<Step[]>([]);
	let future = $state.raw<Step[]>([]);

	const snapshot = (p: DrawPart): Step => ({ id: p.id, s: p.s, w: p.w, h: p.h });
	function remember(p: DrawPart) {
		history = [...history.slice(-60), snapshot(p)];
		future = [];
	}
	/** Applica un passo e restituisce quello che lo annulla. */
	function apply(step: Step): Step | null {
		if ('removed' in step) {
			parts = [...parts.slice(0, step.at), step.removed, ...parts.slice(step.at)];
			return { id: step.removed.id, s: [], w: -1, h: 0 };
		}
		const at = parts.findIndex((p) => p.id === step.id);
		const p = parts[at];
		if (!p || p.t !== 'draw') return null;
		if (step.w < 0) {
			parts = parts.filter((x) => x !== p);
			return { removed: p, at };
		}
		parts = parts.map((x) => (x === p ? { ...p, s: step.s, w: step.w, h: step.h } : x));
		return snapshot(p);
	}
	function undo() {
		if (!drawing && !history.some((s) => 'removed' in s)) return void editor?.chain().focus().undo().run();
		const step = history[history.length - 1];
		if (!step) return;
		history = history.slice(0, -1);
		const back = apply(step);
		if (back) future = [...future, back];
		changed();
	}
	function redo() {
		if (!drawing && !future.length) return void editor?.chain().focus().redo().run();
		const step = future[future.length - 1];
		if (!step) return;
		future = future.slice(0, -1);
		const back = apply(step);
		if (back) history = [...history, back];
		changed();
	}

	function removeDrawing(p: DrawPart) {
		const at = parts.indexOf(p);
		if (p.s.length) {
			history = [...history, { removed: p, at }];
			future = [];
			showToast(t('Disegno tolto'), { label: t('Annulla'), run: undo }, 5000);
		}
		parts = parts.filter((x) => x !== p);
		if (!parts.length) parts = [textPart()];
		activeId = '';
		changed();
	}

	/** Passa al disegno su un riquadro già presente. */
	async function goTo(d: DrawPart) {
		activeId = d.id;
		editor?.commands.blur();
		await tick();
		scroller?.querySelector(`[data-part="${d.id}"]`)?.scrollIntoView({ block: 'nearest' });
	}
	/** Modalità disegno: il riquadro prima del punto in uso (o il primo dopo); se non ce n'è, se ne crea uno. */
	function toDraw() {
		if (active?.t === 'draw') return;
		const cur = parts.findIndex((p) => p.id === activeId);
		const end = cur < 0 ? parts.length : cur;
		const isDraw = (p: (typeof parts)[number]): p is DrawPart => p.t === 'draw';
		const d = parts.slice(0, end).findLast(isDraw) ?? parts.slice(end).find(isDraw);
		void (d ? goTo(d) : addDrawing());
	}
	/** Un nuovo riquadro di disegno dopo il blocco in uso (in fondo se non ce n'è uno). Se ce n'è già uno vuoto, si usa quello. */
	async function addDrawing() {
		const empty = parts.find((p): p is DrawPart => p.t === 'draw' && !p.s.length);
		if (empty) return goTo(empty);
		const cur = parts.findIndex((p) => p.id === activeId);
		let at = cur < 0 ? parts.length : cur + 1;
		const column = scroller?.querySelector<HTMLElement>('[data-column]');
		// il riquadro a schermo è sempre largo quanto la finestra: `w` è quanto occupano i tratti (cresce disegnando),
		// così su uno schermo stretto il disegno non viene rimpicciolito più del necessario
		const d: DrawPart = { t: 'draw', id: partId(), w: Math.min(320, Math.round((column?.clientWidth ?? 344) - 24)), h: isMobile ? 320 : 260, s: [] };
		const list = [...parts];
		const last = list[at - 1];
		if (list.length === 1 && last?.t === 'md' && !last.md.trim()) {
			list.splice(0, 1);
			at = 0;
		}
		list.splice(at, 0, d);
		parts = list;
		await goTo(d);
	}
	/** Si torna a scrivere: nel testo dopo il disegno, creandolo se manca. */
	async function toText() {
		if (active?.t === 'md') return textRefs[active.id]?.focus();
		const cur = parts.findIndex((p) => p.id === activeId);
		let next = parts.slice(cur + 1).find((p): p is TextPart => p.t === 'md');
		if (!next) {
			next = textPart();
			parts = [...parts, next];
		}
		activeId = next.id;
		await tick();
		textRefs[next.id]?.focus();
	}
	function tail(e: PointerEvent) {
		e.preventDefault();
		if (e.pointerType === 'pen') {
			activeId = '';
			void addDrawing();
		} else {
			activeId = parts[parts.length - 1]?.id ?? '';
			void toText();
		}
	}

	let fileInput: HTMLInputElement;
	async function pickImages() {
		const files = [...(fileInput.files ?? [])];
		fileInput.value = '';
		if (!files.length) return;
		if (active?.t !== 'md') await toText();
		await textRefs[activeId]?.addImages(files);
	}

	// ---------- azioni ----------

	const name = () => title.trim() || noteTitle({ title, text: bodyText(parts), preview: JSON.stringify(makePreview(parts)) });
	const fileName = () => name().replace(/[<>:"/\\|?*\n…]+/g, ' ').trim().slice(0, 60) || 'nota';

	async function copyMarkdown() {
		try {
			// le immagini e i disegni negli appunti sarebbero solo una lunga sfilza di lettere
			await navigator.clipboard.writeText([title.trim() ? '# ' + title.trim() : '', textOnlyMarkdown(parts)].filter(Boolean).join('\n\n'));
			showToast(t('Copiata in Markdown'));
		} catch (e) {
			console.error(e);
			showToast(t('Copia non riuscita'));
		}
	}
	async function exportMarkdown() {
		try {
			const dest = await saveDialog({ defaultPath: fileName() + '.md', filters: [{ name: 'Markdown', extensions: ['md'] }] });
			if (!dest) return;
			await invoke('save_text_file', { path: dest, content: toMarkdown(title, parts, drawingPng) });
			showToast(t('Nota esportata'));
		} catch (e) {
			console.error(e);
			showToast(t('Esportazione non riuscita'));
		}
	}
	async function exportImage() {
		const list = parts.filter((p): p is DrawPart => p.t === 'draw' && p.s.length > 0);
		const d = list.find((p) => p.id === activeId) ?? list[0];
		const data = d && drawingPng(d);
		if (!data) return;
		try {
			const dest = await saveDialog({ defaultPath: fileName() + '.png', filters: [{ name: 'PNG', extensions: ['png'] }] });
			if (!dest) return;
			await invoke('save_data_url', { path: dest, data });
			showToast(t('Disegno esportato'));
		} catch (e) {
			console.error(e);
			showToast(t('Esportazione non riuscita'));
		}
	}
	async function toTask() {
		if (!ui.datasetId) return;
		const task = await store.createTask({ title: name().slice(0, 200), description: textOnlyMarkdown(parts) });
		showToast(
			t('Task creato dalla nota'),
			{
				label: t('Vedi'),
				run: async () => {
					await close();
					go({ scope: 'all' });
					await revealTask(task.id, true);
				}
			},
			5000
		);
	}
	function remove() {
		// una nota nuova ancora vuota non è da conservare: si chiude e basta
		if (isNew && isEmptyNote(title, parts)) return void close();
		askTrash(async () => {
			await flush();
			if (exists) await trashNote(id);
			changedSomething = true;
			finish();
		});
	}

	async function choose(keepTheirs: boolean) {
		await flush();
		await memoApi.resolve(id, keepTheirs);
		const m = await memoApi.get(id);
		if (m) fill(m);
		conflict = m?.conflict ?? null;
		comparing = false;
		changedSomething = true;
	}

	/** `marks` cambia a ogni spostamento del cursore: i pulsanti si riaccendono */
	const isOn = (mark: string) => {
		void marks;
		return editor?.isActive(mark) ?? false;
	};
	// l'editor può avvisare mentre l'interfaccia si sta ridisegnando: si aggiorna subito dopo
	const moved = () => queueMicrotask(() => marks++);
	const textTools = [
		{ label: 'Grassetto', icon: Bold, mark: 'bold', run: () => editor?.chain().focus().toggleBold().run() },
		{ label: 'Corsivo', icon: Italic, mark: 'italic', run: () => editor?.chain().focus().toggleItalic().run() },
		{ label: 'Titolo di sezione', icon: Heading2, mark: 'heading', run: () => editor?.chain().focus().toggleHeading({ level: 2 }).run() },
		{ label: 'Elenco puntato', icon: List, mark: 'bulletList', run: () => editor?.chain().focus().toggleBulletList().run() },
		{ label: 'Elenco con caselle', icon: ListChecks, mark: 'taskList', run: () => editor?.chain().focus().toggleTaskList().run() },
		{ label: 'Citazione', icon: Quote, mark: 'blockquote', run: () => editor?.chain().focus().toggleBlockquote().run() },
		{ label: 'Codice', icon: Code, mark: 'codeBlock', run: () => editor?.chain().focus().toggleCodeBlock().run() }
	];
	const theirsParts = $derived(conflict ? parseBody(conflict.memo.body) : []);
	const theirsName = $derived(conflict?.device || t('altro dispositivo'));

	function keys(e: KeyboardEvent) {
		if ((e.ctrlKey || e.metaKey) && drawing && /^[zy]$/i.test(e.key)) {
			e.preventDefault();
			if (e.key.toLowerCase() === 'y' || e.shiftKey) redo();
			else undo();
		}
	}
</script>

<Dialog.Root open={true} onOpenChange={(v) => !v && void close()}>
	<Dialog.Portal>
		<Dialog.Overlay class="fixed inset-0 z-40 bg-black/40 backdrop-blur-[2px]" />
		<Dialog.Content
			class="fixed z-40 flex flex-col overflow-hidden bg-elev shadow-pop {full || isMobile ? 'inset-0' : 'top-1/2 left-1/2 h-[90vh] w-[min(920px,94vw)] -translate-x-1/2 -translate-y-1/2 rounded-2xl border border-border'}"
			style={isMobile ? 'padding-top: env(safe-area-inset-top); padding-bottom: env(safe-area-inset-bottom)' : ''}
			onkeydown={keys}
			onOpenAutoFocus={(e) => e.preventDefault()}
			onInteractOutside={(e) => {
				// l'«Annulla» del messaggio in basso non deve chiudere la nota
				// né la domanda di conferma che le sta sopra
				if (ui.confirm || (e.target as HTMLElement).closest?.('[data-toast]')) e.preventDefault();
			}}
			onEscapeKeydown={(e) => {
				if (picker) {
					e.preventDefault();
					picker = false;
				}
			}}
		>
			<Dialog.Title class="sr-only">{t('Nota')}</Dialog.Title>
			<div class="relative flex shrink-0 items-center gap-1 border-b border-border px-2 py-1.5">
				{#if isMobile}<button class="icon-btn size-10" aria-label={t('Indietro')} onclick={close}><ArrowLeft size={20} /></button>{/if}
				<button class="icon-btn size-10" aria-label={t('Icona e colore')} title={t('Icona e colore')} aria-expanded={picker} onclick={() => (picker = !picker)}><span style="color:{color}"><Icon size={20} /></span></button>
				<input
					class="min-w-0 flex-1 bg-transparent px-1 text-[17px] font-semibold outline-none"
					placeholder={t('Titolo (facoltativo)')}
					aria-label={t('Titolo')}
					bind:value={title}
					oninput={changed}
					onkeydown={(e) => {
						if (e.key === 'Enter') {
							e.preventDefault();
							void toText();
						}
					}}
				/>
				<button
					class="icon-btn size-10 {pinned ? '!text-accent' : ''}"
					aria-label={pinned ? t('Non fissare') : t('Fissa in alto')}
					title={pinned ? t('Non fissare') : t('Fissa in alto')}
					aria-pressed={pinned}
					onclick={() => {
						pinned = !pinned;
						changed();
					}}>{#if pinned}<PinOff size={17} />{:else}<Pin size={17} />{/if}</button
				>
				{#if !isMobile}
					<button class="icon-btn size-10" aria-label={full ? t('Riduci') : t('Occupa tutta la finestra')} title={full ? t('Riduci') : t('Occupa tutta la finestra')} onclick={() => (full = !full)}>
						{#if full}<Minimize2 size={17} />{:else}<Maximize2 size={17} />{/if}
					</button>
				{/if}
				<button class="icon-btn size-10" aria-label={t('Sposta nel cestino')} title={t('Sposta nel cestino')} onclick={remove}><Trash2 size={17} /></button>
				<DropdownMenu.Root>
					<DropdownMenu.Trigger class="icon-btn size-10" aria-label={t('Altre azioni')}><EllipsisVertical size={18} /></DropdownMenu.Trigger>
					<DropdownMenu.Portal>
						<DropdownMenu.Content class="menu" align="end" sideOffset={4}>
							<DropdownMenu.Item class="menu-item" onSelect={copyMarkdown}><Copy size={14} />{t('Copia come Markdown')}</DropdownMenu.Item>
							{#if !isMobile}
								<DropdownMenu.Item class="menu-item" onSelect={exportMarkdown}><FileDown size={14} />{t('Esporta in Markdown')}</DropdownMenu.Item>
								{#if hasDrawing}<DropdownMenu.Item class="menu-item" onSelect={exportImage}><ImageDown size={14} />{t('Esporta il disegno come immagine')}</DropdownMenu.Item>{/if}
							{/if}
							<DropdownMenu.Item class="menu-item" onSelect={toTask}><ListTodo size={14} />{t('Trasforma in task')}</DropdownMenu.Item>
						</DropdownMenu.Content>
					</DropdownMenu.Portal>
				</DropdownMenu.Root>
				{#if !isMobile}<button class="icon-btn size-10" aria-label={t('Chiudi')} onclick={close}><X size={18} /></button>{/if}

				{#if picker}
					<div class="menu absolute top-full left-2 mt-1 w-[280px] !p-2">
						<div class="grid grid-cols-6 gap-1">
							{#each Object.entries(MEMO_ICONS) as [key, I] (key)}
								<button
									class="icon-btn size-10 {icon === key ? 'bg-active !text-fg' : ''}"
									aria-label={key}
									aria-pressed={icon === key}
									onclick={() => {
										icon = key;
										changed();
									}}><I size={18} /></button
								>
							{/each}
						</div>
						<div class="mt-2 flex justify-between px-1">
							{#each MEMO_COLORS as c, i (c)}
								<button
									class="size-7 rounded-full border-2 {color === c ? 'border-fg' : 'border-transparent'}"
									style="background:{c}"
									aria-label="{t('Colore')} {i + 1}"
									aria-pressed={color === c}
									onclick={() => {
										color = c;
										changed();
										picker = false;
									}}
								></button>
							{/each}
						</div>
					</div>
				{/if}
			</div>

			{#if loading}
				<div class="flex-1"></div>
			{:else if comparing && conflict}
				<div class="min-h-0 flex-1 overflow-y-auto p-4">
					<h3 class="font-semibold">{t('Quale versione tieni?')}</h3>
					<p class="mt-1 mb-3 text-[12.5px] text-muted">{t('La nota è stata modificata su due dispositivi. Finché non scegli, ognuno tiene la sua.')}</p>
					<div class="grid gap-3 sm:grid-cols-2">
						{#each [{ theirs: false, label: t('Questo dispositivo'), at: modified, head: title, list: parts }, { theirs: true, label: theirsName, at: conflict.memo.modified_at, head: conflict.memo.title, list: theirsParts }] as v (v.theirs)}
							<div class="flex min-w-0 flex-col rounded-xl border border-border bg-panel">
								<div class="border-b border-border px-3 py-2">
									<div class="truncate font-semibold">{v.label}</div>
									<div class="text-[11.5px] text-faint">{formatStamp(v.at)}</div>
								</div>
								<div class="max-h-[34vh] flex-1 overflow-auto p-3 sm:max-h-[46vh]">
									{#if v.head}<div class="mb-1 font-semibold">{v.head}</div>{/if}
									<NotePreview parts={v.list} />
								</div>
								<div class="border-t border-border p-2"><button class="btn btn-primary w-full justify-center" onclick={() => choose(v.theirs)}>{v.theirs ? t('Tieni quella') : t('Tieni questa')}</button></div>
							</div>
						{/each}
					</div>
					<div class="mt-3 flex justify-center"><button class="btn" onclick={() => (comparing = false)}>{t('Rimanda')}</button></div>
				</div>
			{:else}
				{#if conflict}
					<button class="flex shrink-0 items-center gap-2 border-b border-border bg-p2/10 px-3 py-1.5 text-left text-[12.5px]" onclick={() => void flush().then(() => (comparing = true))}>
						<TriangleAlert size={14} class="shrink-0 text-p2" />
						<span class="min-w-0 flex-1">{t('Modificata anche su «{d}».', { d: theirsName })}</span>
						<span class="font-semibold text-accent">{t('Scegli')}</span>
					</button>
				{/if}

				<!-- barra degli strumenti: non deve togliere il cursore dal testo -->
				<!-- svelte-ignore a11y_no_static_element_interactions -->
				<div class="flex shrink-0 flex-wrap items-center gap-1 border-b border-border px-2 py-1" onpointerdown={(e) => e.preventDefault()}>
					<div class="mr-1 flex rounded-lg border border-border p-0.5" role="group" aria-label={t('Modo')}>
						<button class="flex h-7 items-center gap-1 rounded-md px-2 text-[12px] font-medium {!drawing ? 'bg-active' : 'text-muted'}" aria-pressed={!drawing} onclick={toText}><Type size={14} />{t('Testo')}</button>
						<button class="flex h-7 items-center gap-1 rounded-md px-2 text-[12px] font-medium {drawing ? 'bg-active' : 'text-muted'}" aria-pressed={drawing} onclick={toDraw}><Signature size={14} />{t('Disegno')}</button>
					</div>
					<button class="icon-btn size-9" aria-label={t('Annulla')} title={t('Annulla')} disabled={drawing && !history.length} onclick={undo}><Undo2 size={16} /></button>
					<button class="icon-btn size-9" aria-label={t('Ripeti')} title={t('Ripeti')} disabled={drawing && !future.length} onclick={redo}><Redo2 size={16} /></button>
					<span class="mx-1 h-5 w-px bg-border"></span>
					{#if drawing}
						<button class="icon-btn size-9" aria-label={t('Nuovo disegno')} title={t('Nuovo disegno')} onclick={() => void addDrawing()}><SquarePlus size={16} /></button>
						<span class="mx-1 h-5 w-px bg-border"></span>
						{#each [{ kind: 'pen', label: 'Penna', icon: Pen }, { kind: 'hl', label: 'Evidenziatore', icon: Highlighter }, { kind: 'er', label: 'Gomma', icon: Eraser }] as const as b (b.kind)}
							<button class="icon-btn size-9 {tool.kind === b.kind ? 'bg-active !text-fg' : ''}" aria-label={t(b.label)} title={t(b.label)} aria-pressed={tool.kind === b.kind} onclick={() => (tool.kind = b.kind)}><b.icon size={16} /></button>
						{/each}
						<span class="mx-1 h-5 w-px bg-border"></span>
						{#each INKS as c, i (c)}
							<button
								class="size-6 rounded-full border-2 {tool.ink === c ? 'border-accent' : 'border-transparent'}"
								style="background:{c === 'ink' ? 'var(--fg)' : c}"
								aria-label="{t('Inchiostro')} {i + 1}"
								aria-pressed={tool.ink === c}
								onclick={() => {
									tool.ink = c;
									if (tool.kind === 'er') tool.kind = 'pen';
								}}
							></button>
						{/each}
						<span class="mx-1 h-5 w-px bg-border"></span>
						{#each WIDTHS as w, i (w)}
							<button class="icon-btn size-9 {tool.width === w ? 'bg-active' : ''}" aria-label={t(['Sottile', 'Medio', 'Spesso'][i])} title={t(['Sottile', 'Medio', 'Spesso'][i])} aria-pressed={tool.width === w} onclick={() => (tool.width = w)}><span class="block rounded-full bg-fg" style="width:{4 + i * 4}px;height:{4 + i * 4}px"></span></button>
						{/each}
					{:else}
						{#each textTools as b (b.mark)}
							<button class="icon-btn size-9 {isOn(b.mark) ? 'bg-active !text-fg' : ''}" aria-label={t(b.label)} title={t(b.label)} aria-pressed={isOn(b.mark)} onclick={b.run}><b.icon size={16} /></button>
						{/each}
						<button class="icon-btn size-9" aria-label={t('Inserisci immagine')} title={t('Inserisci immagine')} onclick={() => fileInput.click()}><ImagePlus size={16} /></button>
					{/if}
				</div>

				<div bind:this={scroller} class="flex min-h-0 flex-1 flex-col overflow-y-auto">
					<div data-column class="flex w-full flex-1 flex-col px-3 pt-3 pb-1">
						{#key revision}
							{#each parts as p (p.id)}
								<div data-part={p.id}>
									{#if p.t === 'md'}
										<TextBlock
											bind:this={textRefs[p.id]}
											part={p}
											placeholder={parts.length === 1 ? t('Scrivi, incolla del Markdown o passa al disegno') : ''}
											onchange={changed}
											onfocus={(e) => {
												editor = e;
												activeId = p.id;
											}}
											onstate={moved}
										/>
									{:else}
										<DrawBlock
											part={p}
											{tool}
											{scroller}
											active={activeId === p.id}
											onbefore={() => remember(p)}
											onchange={changed}
											onfocus={() => {
												if (activeId !== p.id) {
													editor?.commands.blur();
													activeId = p.id;
												}
											}}
											onremove={() => removeDrawing(p)}
										/>
									{/if}
								</div>
							{/each}
						{/key}
						<!-- svelte-ignore a11y_no_static_element_interactions -->
						<div class="min-h-24 flex-1" onpointerdown={tail}></div>
					</div>
				</div>
				<div class="flex shrink-0 justify-between gap-3 border-t border-border px-3 py-1 text-[11.5px] text-faint tabular-nums">
					<span class="min-w-0 truncate"><span class="max-[379px]:hidden">{t('Salvataggio automatico attivo')}</span><span class="min-[380px]:hidden">{t('Salvataggio automatico')}</span></span>
					<span class="shrink-0">{modified ? t('Salvata, {when}', { when: formatStamp(modified) }) : ''}</span>
				</div>
			{/if}
			<input bind:this={fileInput} type="file" accept="image/*" multiple class="hidden" onchange={pickImages} />
		</Dialog.Content>
	</Dialog.Portal>
</Dialog.Root>
