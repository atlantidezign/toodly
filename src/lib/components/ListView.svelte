<script lang="ts">
	import { flip } from 'svelte/animate';
	import { SvelteSet } from 'svelte/reactivity';
	import { ChevronRight, Inbox } from '@lucide/svelte';
	import TaskRow from './TaskRow.svelte';
	import QuickInput from './QuickInput.svelte';
	import GroupRow from './GroupRow.svelte';
	import { FolderPlus, LayoutTemplate } from '@lucide/svelte';
	import { collapsedGroups, loadCollapsed, toggleGroup, expandGroup } from '../groupui.svelte';
	import { currentWorkspace } from '../db';
	import { t, locale } from '../i18n.svelte';
	import { economyByGroup, summarize, type Summary } from '../money';
	import { ecoShow, sumOf } from '../economy.svelte';
	import MoneyChip from './MoneyChip.svelte';
	import { store } from '../store.svelte';
	import { setVisibleOrder } from '../selection.svelte';
	import { nav, ui } from '../nav.svelte';
	import { inScope, parseScope, sortTasks } from '../views';
	import { parseQuick } from '../quickparse';
	import { requestCreate } from '../quickcreate.svelte';
	import { addDays, todayISO, toMinutes, formatDayLong } from '../dates';
	import { mIn } from '../motion';
	import { drag, dropzone, type DropEvent } from '../dnd.svelte';
	import type { Group, Task } from '../types';

	const scopeInfo = $derived(parseScope(nav.scope));
	const matched = $derived(store.tasks.filter((t) => inScope(t, nav.scope, store.filters, store.blockedIds)));
	const matchedIds = $derived(new Set(matched.map((t) => t.id)));
	const sorted = $derived(sortTasks(matched, nav.sort));

	// cartelle aperte/chiuse: ricordate per ogni vista (lista, filtro…) di ogni set, riapplicate prima del disegno
	$effect.pre(() => {
		loadCollapsed(currentWorkspace(), nav.scope);
	});

	const collapsed = new SvelteSet<string>();
	let showDone = $state(true);
	let mark = $state<{ id: string; pos: 'before' | 'after' } | null>(null);

	const childMap = $derived.by(() => {
		const m = new Map<string, Task[]>();
		for (const t of sorted) {
			if (t.parent_id && matchedIds.has(t.parent_id)) {
				const a = m.get(t.parent_id) ?? [];
				a.push(t);
				m.set(t.parent_id, a);
			}
		}
		return m;
	});
	const isRoot = (t: Task) => !t.parent_id || !matchedIds.has(t.parent_id);

	interface Row { task: Task; depth: number; sub: number; hasChildren: boolean; num: number }
	function flatten(roots: Task[], base = 0): Row[] {
		const out: Row[] = [];
		// num: posizione progressiva tra i fratelli (stesso livello, i gruppi non contano)
		const walk = (t: Task, depth: number, num: number, sub = 0) => {
			const kids = childMap.get(t.id) ?? [];
			out.push({ task: t, depth, sub, hasChildren: kids.length > 0, num });
			if (!collapsed.has(t.id)) kids.forEach((k, i) => walk(k, depth + 1, i + 1, sub + 1));
		};
		roots.forEach((r, i) => walk(r, base, i + 1));
		return out;
	}
	const doneRows = $derived(flatten(sorted.filter((t) => isRoot(t) && t.completed)));

	// ---- gruppi (cartelle) ----------------------------------------------------
	/** Gruppo effettivo di un task (un riferimento a un gruppo inesistente vale "nessun gruppo"). */
	const groupOf = (t: Task) => (t.group_id && store.groupsById.has(t.group_id) ? t.group_id : null);

	type Item =
		| { kind: 'group'; group: Group; depth: number; count: GroupCount; collapsed: boolean; money: Summary | null }
		| { kind: 'add'; group: Group; depth: number }
		| { kind: 'row'; row: Row };

	type GroupCount = { total: number; high: number; medium: number };

	let addingIn = $state<string | null>(null);

	const rootsByGroup = $derived.by(() => {
		const m = new Map<string | null, Task[]>();
		for (const t of sorted) {
			if (!isRoot(t) || t.completed) continue;
			const g = groupOf(t);
			const a = m.get(g) ?? [];
			a.push(t);
			m.set(g, a);
		}
		return m;
	});
	/** N. di task aperti (radice) in un gruppo, sottogruppi inclusi: totale e, a parte, priorità alta/media. */
	const counts = $derived.by(() => {
		const c = new Map<string, GroupCount>();
		const calc = (id: string): GroupCount => {
			const own = rootsByGroup.get(id) ?? [];
			const n: GroupCount = {
				total: own.length,
				high: own.filter((t) => t.priority === 3).length,
				medium: own.filter((t) => t.priority === 2).length
			};
			for (const g of store.groupChildren(id)) {
				const sub = calc(g.id);
				n.total += sub.total;
				n.high += sub.high;
				n.medium += sub.medium;
			}
			c.set(id, n);
			return n;
		};
		for (const g of store.groupChildren(null)) calc(g.id);
		return c;
	});

	/** Importi stimati per gruppo (sotto-gruppi e sotto-task compresi), solo con «Economia» attiva. */
	const econ = $derived(ecoShow('list') ? economyByGroup(matched, store.groups, (id) => store.listOf(id)) : null);
	const moneyOf = (gid: string): Summary | null => {
		const tot = econ?.get(gid);
		return tot ? summarize(tot, t, locale()) : null;
	};

	const items = $derived.by(() => {
		const build = (parent: string | null, depth: number): Item[] => {
			const out: Item[] = [];
			// 1) prima i sottogruppi…
			for (const g of store.groupChildren(parent)) {
				const count = counts.get(g.id) ?? { total: 0, high: 0, medium: 0 };
								const isCollapsed = collapsedGroups.has(g.id);
				out.push({ kind: 'group', group: g, depth, count, collapsed: isCollapsed, money: moneyOf(g.id) });
				if (!isCollapsed) {
					if (addingIn === g.id) out.push({ kind: 'add', group: g, depth: depth + 1 });
					out.push(...build(g.id, depth + 1));
				}
			}
			// 2) …poi i task dello stesso livello
			for (const row of flatten(rootsByGroup.get(parent) ?? [], depth)) out.push({ kind: 'row', row });
			return out;
		};
		return build(null, 0);
	});
	// ---- «Oggi» e «Prossimi 7 giorni»: sezioni per giorno (Scaduti, Oggi, Domani…) con il carico pianificato ----
	const dateMode = $derived(nav.scope === 'today' || nav.scope === 'next7');
	interface Section { key: string; label: string; tone: 'late' | 'today' | 'normal'; rows: Row[]; count: number; minutes: number; untimed: number }
	const sections = $derived.by((): Section[] => {
		if (!dateMode) return [];
		const today = todayISO();
		const tomorrow = addDays(today, 1);
		const buckets = new Map<string, Task[]>();
		for (const x of sorted) {
			if (!isRoot(x) || x.completed || !x.due_date) continue;
			const k = x.due_date < today ? 'late' : x.due_date;
			const a = buckets.get(k) ?? [];
			a.push(x);
			buckets.set(k, a);
		}
		const keys = [...buckets.keys()].sort((a, b) => (a === 'late' ? -1 : b === 'late' ? 1 : a.localeCompare(b)));
		return keys.map((k) => {
			let list = buckets.get(k)!;
			// a parità di sezione prima i task con orario (in ordine d'orario), poi gli altri nell'ordine scelto
			if (nav.sort === 'manual') {
				const timed = list.filter((x) => x.start_time).sort((a, b) => (toMinutes(a.start_time) ?? 0) - (toMinutes(b.start_time) ?? 0));
				list = [...timed, ...list.filter((x) => !x.start_time)];
			}
			let minutes = 0;
			let untimed = 0;
			for (const x of list) {
				const s = toMinutes(x.start_time);
				const e = toMinutes(x.end_time);
				if (s !== null && e !== null && e > s) minutes += e - s;
				else untimed++;
			}
			return {
				key: k,
				label: k === 'late' ? t('Scaduti') : k === today ? t('Oggi') : k === tomorrow ? t('Domani') : formatDayLong(k),
				tone: k === 'late' ? 'late' : k === today ? 'today' : 'normal',
				rows: flatten(list),
				count: list.length,
				minutes,
				untimed
			};
		});
	});
	const fmtLoad = (min: number) => (min >= 60 ? `${Math.floor(min / 60)}h${min % 60 ? ' ' + (min % 60) + 'm' : ''}` : `${min}m`);
	const openRows = $derived(dateMode ? sections.flatMap((s) => s.rows) : items.flatMap((i) => (i.kind === 'row' ? [i.row] : [])));
	$effect(() => setVisibleOrder([...openRows, ...doneRows].map((r) => r.task.id)));
	const doneCount = $derived(matched.filter((t) => t.completed).length);
	const itemKey = (i: Item) => (i.kind === 'row' ? 't:' + i.row.task.id : (i.kind === 'group' ? 'g:' : 'a:') + i.group.id);

	/** nella vista di un'etichetta i nuovi task la ricevono */
	const scopeTags = (tags: string[]) => (scopeInfo.kind === 'tag' ? [...tags, scopeInfo.id] : tags);

	function addInGroup(group: Group, text: string) {
		const p = parseQuick(text, store.lists);
		if (!p.title) return;
		const t = todayISO();
		requestCreate({
			title: p.title,
			group_id: group.id,
			tags: scopeTags(p.tags),
			priority: p.priority || (nav.scope === 'important' ? 3 : 0),
			list_id: p.list_id ?? (scopeInfo.kind === 'list' ? scopeInfo.id : null),
			due_date: p.due_date ?? (nav.scope === 'today' ? t : nav.scope === 'next7' ? addDays(t, 1) : null)
		}, false);
		addingIn = null;
	}

	// zona "livello principale": sposta fuori dai gruppi
	const dragging = $derived(drag.active && (drag.payload?.type === 'group' || (drag.payload?.type === 'task' && !!store.byId.get(drag.payload.id)?.group_id)));
	let overRoot = $state(false);
	async function dropRoot(e: DropEvent) {
		overRoot = false;
		const p = e.payload;
		if (p.type === 'group') await store.updateGroup(p.id, { parent_id: null });
		else if (p.type === 'task') await store.moveToGroup(p.id, null);
	}

	function add(text: string) {
		const p = parseQuick(text, store.lists);
		if (!p.title) return;
		const t = todayISO();
		// nella Lista il dettaglio non si apre: si può continuare a scrivere task di seguito
		requestCreate({
			title: p.title,
			tags: scopeTags(p.tags),
			priority: p.priority || (nav.scope === 'important' ? 3 : 0),
			list_id: p.list_id ?? (scopeInfo.kind === 'list' ? scopeInfo.id : null),
			due_date: p.due_date ?? (nav.scope === 'today' ? t : nav.scope === 'next7' ? addDays(t, 1) : null)
		}, false);
	}

	// ---- riordino manuale ---------------------------------------------------
	function over(row: Row, e: DropEvent) {
		if (nav.sort !== 'manual') return;
		const pos = e.y < e.rect.top + e.rect.height / 2 ? 'before' : 'after';
		if (mark?.id !== row.task.id || mark.pos !== pos) mark = { id: row.task.id, pos };
	}
	async function drop(row: Row, e: DropEvent) {
		const m = mark;
		mark = null;
		if (nav.sort !== 'manual' || !m) return;
		const moved = store.byId.get(e.payload.id);
		if (!moved) return;
		// non si può inserire un task dentro la propria discendenza
		if (store.descendants(moved.id).some((d) => d.id === row.task.id)) return;
		const target = row.task;
		const parentId = target.parent_id && matchedIds.has(target.parent_id) ? target.parent_id : null;
		const tg = groupOf(target);
		const siblings = sorted.filter((t) => (parentId ? t.parent_id === parentId : isRoot(t) && groupOf(t) === tg) && t.completed === target.completed && t.id !== moved.id);
		let idx = siblings.findIndex((s) => s.id === target.id);
		if (idx < 0) idx = siblings.length;
		else if (m.pos === 'after') idx++;
		const extra: Partial<Task> = { parent_id: parentId, group_id: parentId ? null : tg };
		await store.reorder(moved.id, siblings.map((s) => s.id), idx, extra);
		if (parentId) {
			const parent = store.byId.get(parentId);
			if (parent && parent.list_id !== moved.list_id) await store.moveToList(moved.id, parent.list_id);
		}
	}
</script>

<div class="flex h-full flex-col" data-scroll="y">
	<div class="flex min-h-0 w-full flex-1 flex-col px-4 pt-4">
		<div class="flex items-center gap-2">
			<div class="min-w-0 flex-1"><QuickInput onsubmit={add} placeholder={t('Aggiungi un task…   (!alta  @domani  #lista)')} /></div>
			<button class="btn hidden h-10 shrink-0 sm:inline-flex" title={t('Nuovo task da un modello')} onclick={() => (ui.templatesOpen = true)}><LayoutTemplate size={16} />{t('Modello')}</button>
			<button class="btn hidden h-10 shrink-0 sm:inline-flex" title={t('Nuovo gruppo')} onclick={() => (ui.groupEditor = 'new')}><FolderPlus size={16} />{t('Gruppo')}</button>
		</div>
		<div class="mt-3 min-h-0 flex-1 overflow-auto pb-24" data-scroll="y">
			{#if (dateMode ? sections.length === 0 : items.length === 0) && doneRows.length === 0}
				<div class="grid place-items-center gap-2 pt-24 text-center text-muted" in:mIn={{ y: 8 }}>
					<Inbox size={36} strokeWidth={1.4} class="text-faint" />
					<p class="font-medium text-fg">{nav.scope === 'today' ? t('Niente in programma per oggi') : nav.scope === 'next7' ? t('Niente in programma nei prossimi 7 giorni') : t('Nessun task qui')}</p>
					<p class="max-w-[360px] text-[12.5px]">{t('Scrivi un task nella barra qui sopra e premi Invio. Puoi usare !alta, @domani e #lista.')}</p>
					<p class="text-[12px] text-faint">{t('Suggerimento: Ctrl+K per cercare, Ctrl+Z per annullare.')}</p>
				</div>
			{/if}
			{#if dragging}
				<div
					class="fixed bottom-6 left-1/2 z-30 grid h-11 w-[min(520px,70vw)] -translate-x-1/2 place-items-center rounded-xl border border-dashed bg-elev text-[12.5px] shadow-pop transition-colors {overRoot ? 'border-accent bg-accent/10 text-accent' : 'border-border text-muted'}"
					use:dropzone={{ accept: (p) => p?.type === 'group' || p?.type === 'task', over: () => (overRoot = true), leave: () => (overRoot = false), drop: dropRoot }}
					in:mIn={{ y: -6, duration: 0.18 }}
				>{t('Sposta fuori dai gruppi (livello principale)')}</div>
			{/if}
			{#if dateMode}
				{#each sections as sec (sec.key)}
					<div class="mt-4 mb-1 flex items-baseline gap-2 px-2 first:mt-0" in:mIn|local={{ y: -6, duration: 0.22 }}>
						<span class="text-[12px] font-semibold tracking-wide uppercase {sec.tone === 'late' ? 'text-p3' : sec.tone === 'today' ? 'text-accent' : 'text-muted'}">{sec.label}</span>
						<span class="text-[11.5px] text-faint">
							{sec.count === 1 ? t('1 attività') : t('{n} attività', { n: sec.count })}{#if sec.minutes > 0} · {fmtLoad(sec.minutes)} {t('pianificate')}{#if sec.untimed > 0}, {sec.untimed} {t('senza orario')}{/if}{/if}
							{#if ecoShow('list')}<MoneyChip money={sumOf(sec.rows.map((r) => r.task))} class="ml-2 align-middle" />{/if}
						</span>
					</div>
					{#each sec.rows as row (row.task.id)}
						<div animate:flip={{ duration: 220 }} in:mIn|local={{ y: -6, duration: 0.22 }}>
							<TaskRow
								task={row.task}
								depth={row.depth} sub={row.sub}
								hasChildren={row.hasChildren}
								num={row.num}
								expanded={!collapsed.has(row.task.id)}
								showList={true}
								ontoggleexpand={() => (collapsed.has(row.task.id) ? collapsed.delete(row.task.id) : collapsed.add(row.task.id))}
							/>
						</div>
					{/each}
				{/each}
			{:else}
			{#each items as it (itemKey(it))}
				<div animate:flip={{ duration: 220 }} in:mIn|local={{ y: -6, duration: 0.22 }}>
					{#if it.kind === 'group'}
						<GroupRow
							group={it.group}
							depth={it.depth}
							count={it.count}
							collapsed={it.collapsed}
							money={it.money}
							ontoggle={() => toggleGroup(it.group.id)}
							onaddtask={() => { expandGroup(it.group.id); addingIn = addingIn === it.group.id ? null : it.group.id; }}
						/>
					{:else if it.kind === 'add'}
						<div style="padding-left:{6 + it.depth * 26 + 20}px" class="py-1 pr-2">
							<QuickInput compact autofocus placeholder={t('Nuovo task in «{name}»…', { name: it.group.name })} onsubmit={(x) => addInGroup(it.group, x)} />
						</div>
					{:else}
						{@const row = it.row}
						<TaskRow
							task={row.task}
							depth={row.depth} sub={row.sub}
							hasChildren={row.hasChildren}
							num={row.num}
							expanded={!collapsed.has(row.task.id)}
							sortable={nav.sort === 'manual'}
							showList={scopeInfo.kind !== 'list'}
							dropMark={mark?.id === row.task.id ? mark.pos : null}
							ontoggleexpand={() => (collapsed.has(row.task.id) ? collapsed.delete(row.task.id) : collapsed.add(row.task.id))}
							onover={(e) => over(row, e)}
							onleave={() => (mark = null)}
							ondrop={(e) => drop(row, e)}
						/>
					{/if}
				</div>
			{/each}
			{/if}

			{#if doneCount > 0}
				<button class="mt-5 mb-1 flex items-center gap-1.5 px-2 text-[12px] font-medium text-muted hover:text-fg" onclick={() => (showDone = !showDone)}>
					<ChevronRight size={14} class="transition-transform duration-150 {showDone ? 'rotate-90' : ''}" />
					{t('Completati')} · {doneCount}
				</button>
				{#if showDone}
					{#each doneRows as row (row.task.id)}
						<div animate:flip={{ duration: 220 }} in:mIn|local={{ y: -6, duration: 0.22 }}>
							<TaskRow task={row.task} depth={row.depth} sub={row.sub} hasChildren={row.hasChildren} num={row.num} expanded={!collapsed.has(row.task.id)} showList={scopeInfo.kind !== 'list'}
								ontoggleexpand={() => (collapsed.has(row.task.id) ? collapsed.delete(row.task.id) : collapsed.add(row.task.id))} />
						</div>
					{/each}
				{/if}
			{/if}
		</div>
	</div>
</div>
