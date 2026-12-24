<script lang="ts">
	import { onMount, type Snippet } from 'svelte';
	import { onBackButtonPress, exit } from '@tauri-apps/api/app';
	import { List as ListIcon, Columns3, CalendarDays, Menu, Search, X, RefreshCw } from '@lucide/svelte';
	import Sidebar from './Sidebar.svelte';
	import TaskDrawer from './TaskDrawer.svelte';
	import NewsButton from './NewsButton.svelte';
	import { t } from '../i18n.svelte';
	import { store } from '../store.svelte';
	import { nav, go, ui } from '../nav.svelte';
	import { parseScope } from '../views';
	import { ChevronLeft, ChevronRight } from '@lucide/svelte';
	import { addDays, addMonths, formatDayShort, formatMonth, todayISO } from '../dates';
	import { MOBILE_MODES } from '../platform';
	import { mIn, mOut } from '../motion';
	import { sync, syncAll } from '../sync.svelte';
	import { overallLink } from '../syncstatus';
	import { vaultNav } from '../vault.svelte';

	let { children }: { children: Snippet } = $props();
	let drawer = $state(false);
	const link = $derived(overallLink(sync.remoteIds, sync.links));
	const syncLabel = $derived(t('Sincronizza ora') + (link === 'ok' ? ' · ' + t('ultima riuscita') : link === 'error' ? ' · ' + t('PC non raggiungibile') : ''));

	const tabs = [
		{ id: 'list', label: 'Lista', icon: ListIcon },
		{ id: 'kanban', label: 'Kanban', icon: Columns3 },
		{ id: 'calendar', label: 'Calendario', icon: CalendarDays }
	] as const;

	const SMART: Record<string, string> = { today: 'Oggi', next7: 'Prossimi 7 giorni', important: 'Importanti', all: 'Tutti i task', inbox: 'Inbox' };
	const isTool = $derived(nav.scope === 'vault' || nav.scope === 'notes');
	const title = $derived.by(() => {
		if (nav.scope === 'vault') return t('Vault password');
		if (nav.scope === 'notes') return t('Note');
		const s = parseScope(nav.scope);
		if (s.kind === 'list') return store.listOf(s.id)?.name ?? t('Lista');
		if (s.kind === 'tag') return '#' + s.id;
		if (s.kind === 'filter') return store.filters.find((f) => f.id === s.id)?.name ?? t('Filtro');
		return t(SMART[s.id] ?? 'toodly');
	});

	const rangeLabel = $derived(nav.cal === 'month' ? formatMonth(nav.date) : `${formatDayShort(nav.date)} – ${formatDayShort(addDays(nav.date, 2))}`);
	const step = (dir: 1 | -1) => go({ d: nav.cal === 'month' ? addMonths(nav.date, dir) : addDays(nav.date, 3 * dir) });

	// tasto Indietro di Android: chiude prima ciò che è aperto (dialoghi, menu, scheda del task), solo alla fine esce
	onMount(() => {
		let off: (() => Promise<void>) | undefined;
		onBackButtonPress(() => {
			if (document.querySelector('[role=dialog], [role=menu], [role=listbox]')) {
				document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
			} else if (drawer) drawer = false;
			else if (vaultNav.close?.()) {
				/* chiuso il dettaglio del vault */
			} else if (nav.scope === 'vault' || nav.scope === 'notes') go({ scope: 'today' });
			else if (ui.selectedTaskId) ui.selectedTaskId = null;
			else if (nav.mode !== 'list') go({ mode: 'list' });
			else void exit(0);
		})
			.then((l) => (off = () => l.unregister()))
			.catch(() => {}); // fuori da Android non esiste: resta il comportamento predefinito
		return () => void off?.();
	});

	// sul telefono esistono solo List, Kanban e Calendar
	$effect(() => {
		if (!(MOBILE_MODES as readonly string[]).includes(nav.mode)) go({ mode: 'list' });
	});
	// scegliendo una voce dal menu laterale, il menu si chiude
	$effect(() => {
		nav.scope;
		drawer = false;
	});
</script>

<div class="flex h-screen w-screen flex-col overflow-hidden bg-panel" style="padding-top: env(safe-area-inset-top)">
	<header class="flex h-14 shrink-0 items-center gap-1 border-b border-border px-2">
		<button class="icon-btn size-11" aria-label={t('Menu')} onclick={() => (drawer = true)}><Menu size={22} /></button>
		<h1 class="min-w-0 flex-1 truncate px-1 text-[17px] font-semibold tracking-tight">{title}</h1>
		<NewsButton mobile />
		{#if sync.remotes > 0}
			<button class="icon-btn relative size-11" aria-label={syncLabel} disabled={sync.busy} onclick={() => syncAll(true)}>
				<RefreshCw size={19} class={sync.busy ? 'animate-spin' : ''} />
				{#if link && !sync.busy}<span class="absolute top-2 right-2 size-2.5 rounded-full border-2 border-panel {link === 'ok' ? 'bg-emerald-500' : 'bg-p3'}" aria-hidden="true"></span>{/if}
			</button>
		{/if}
		{#if !isTool}<button class="icon-btn size-11" aria-label={t('Cerca')} onclick={() => (ui.searchOpen = true)}><Search size={20} /></button>{/if}
	</header>

	{#if isTool}
		<!-- vault e note hanno la loro barra -->
	{:else if nav.mode === 'kanban'}
		<div class="flex shrink-0 gap-1 border-b border-border px-3 py-1.5">
			{#each [['status', 'Per stato'], ['priority', 'Per priorità']] as [id, label]}
				<button class="h-8 flex-1 rounded-md text-[13px] font-medium {nav.group === id ? 'bg-hover text-fg' : 'text-muted'}" onclick={() => go({ group: id === 'status' ? null : id })}>{t(label)}</button>
			{/each}
		</div>
	{:else if nav.mode === 'calendar'}
		<div class="flex shrink-0 items-center gap-1 border-b border-border px-2 py-1.5">
			<button class="icon-btn size-9" aria-label={t('Precedente')} onclick={() => step(-1)}><ChevronLeft size={18} /></button>
			<button class="btn h-8" onclick={() => go({ d: todayISO() })}>{t('Oggi')}</button>
			<button class="icon-btn size-9" aria-label={t('Successivo')} onclick={() => step(1)}><ChevronRight size={18} /></button>
			<span class="min-w-0 flex-1 truncate px-1 text-[13px] font-semibold capitalize">{rangeLabel}</span>
			{#each [['week', 'Giorni'], ['month', 'Mese']] as [id, label]}
				<button class="h-8 rounded-md px-2.5 text-[12.5px] font-medium {nav.cal === id ? 'bg-hover text-fg' : 'text-muted'}" onclick={() => go({ cal: id })}>{t(label)}</button>
			{/each}
		</div>
	{/if}

	<div class="relative min-h-0 flex-1 overflow-hidden">
		{@render children()}
		<TaskDrawer />
	</div>

	{#if !isTool}
	<nav class="flex shrink-0 border-t border-border bg-elev" style="padding-bottom: env(safe-area-inset-bottom)" aria-label={t('Viste')}>
		{#each tabs as tab (tab.id)}
			<button
				class="flex h-14 flex-1 flex-col items-center justify-center gap-0.5 text-[11px] font-medium {nav.mode === tab.id ? 'text-accent' : 'text-muted'}"
				aria-pressed={nav.mode === tab.id}
				onclick={() => go({ mode: tab.id })}
			>
				<tab.icon size={21} />{t(tab.label)}
			</button>
		{/each}
	</nav>
	{/if}
</div>

{#if drawer}
	<div class="fixed inset-0 z-40 flex" style="padding-top: env(safe-area-inset-top); padding-bottom: env(safe-area-inset-bottom)">
		<div class="absolute inset-0 bg-black/45" role="presentation" onclick={() => (drawer = false)} in:mIn={{ duration: 0.15 }} out:mOut={{ duration: 0.12 }}></div>
		<div class="relative h-full w-[min(86vw,330px)] shadow-pop" in:mIn={{ x: -24, duration: 0.2 }} out:mOut={{ x: -24, duration: 0.14 }}>
			<Sidebar mobile />
			<button class="icon-btn absolute top-3 right-2 size-9" aria-label={t('Chiudi')} onclick={() => (drawer = false)}><X size={18} /></button>
		</div>
	</div>
{/if}
