<script lang="ts">
	import Modal from './Modal.svelte';
	import Select from './Select.svelte';
	import { t } from '../i18n.svelte';
	import { vaultApi, type VaultHeader, type GroupPayload } from '../vault';
	import { toastVaultError } from '../vault.svelte';

	let {
		id,
		parent,
		groups,
		groupPath,
		onclose,
		onsaved
	}: { id: string | null; parent: string | null; groups: VaultHeader[]; groupPath: (id: string | null) => string; onclose: () => void; onsaved: () => void } = $props();

	let open = $state(true);
	let name = $state('');
	let parentId = $state('');
	let error = $state('');
	let loaded = false;

	$effect(() => {
		if (loaded) return;
		loaded = true;
		const g = id ? groups.find((x) => x.id === id) : null;
		name = g?.title ?? '';
		parentId = (g ? g.parent_id : parent) ?? '';
	});
	$effect(() => {
		if (!open) onclose();
	});

	/** Il gruppo stesso e i suoi discendenti non possono essere il suo genitore. */
	const blocked = $derived.by(() => {
		const s = new Set<string>();
		if (!id) return s;
		s.add(id);
		let grew = true;
		while (grew) {
			grew = false;
			for (const g of groups) if (g.parent_id && s.has(g.parent_id) && !s.has(g.id)) (s.add(g.id), (grew = true));
		}
		return s;
	});
	const options = $derived([
		{ value: '', label: t('Livello principale') },
		...groups.filter((g) => !blocked.has(g.id)).map((g) => ({ value: g.id, label: groupPath(g.id) })).sort((a, b) => a.label.localeCompare(b.label))
	]);

	async function save() {
		const n = name.trim();
		if (!n) {
			error = t('Il nome del gruppo è obbligatorio');
			return;
		}
		const existing = id ? groups.find((x) => x.id === id) : null;
		const payload: GroupPayload = { kind: 'group', name: n, parent_id: parentId || null, icon: existing?.icon ?? null };
		try {
			await vaultApi.save(id, payload);
			onsaved();
		} catch (e) {
			toastVaultError(e);
		}
	}
</script>

<Modal bind:open title={id ? t('Modifica gruppo') : t('Nuovo gruppo')} width={400}>
	<form class="space-y-4" onsubmit={(e) => { e.preventDefault(); save(); }}>
		<div>
			<label class="mb-1 block text-[12.5px] font-medium" for="vg-name">{t('Nome')}</label>
			<!-- svelte-ignore a11y_autofocus -->
			<input id="vg-name" class="field" autofocus bind:value={name} />
			{#if error}<p class="mt-1 text-[12px] text-p3">{error}</p>{/if}
		</div>
		<div>
			<div class="mb-1 text-[12.5px] font-medium">{t('Dentro')}</div>
			<Select value={parentId} {options} onchange={(v) => (parentId = v)} />
		</div>
		<div class="flex justify-end gap-2">
			<button type="button" class="btn" onclick={() => (open = false)}>{t('Annulla')}</button>
			<button type="submit" class="btn btn-primary">{t('Salva')}</button>
		</div>
	</form>
</Modal>
