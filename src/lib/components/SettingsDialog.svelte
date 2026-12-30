<script lang="ts">
	import { untrack } from 'svelte';
	import { Switch } from 'bits-ui';
	import { disable, enable, isEnabled } from '@tauri-apps/plugin-autostart';
	import { Sun, Moon, Monitor, Power, Database, Archive, Info, Eraser } from '@lucide/svelte';
	import Modal from './Modal.svelte';
	import { ui, nav, go, showToast, askConfirm } from '../nav.svelte';
	import { resetAllData } from '../backup';
	import { memoApi } from '../memos';
	import { invoke } from '@tauri-apps/api/core';
	import { theme, setTheme, setThemeStyle, isDarkOnly, THEME_STYLES, type Theme, type ThemeStyle } from '../theme.svelte';
	import { quitApp } from '../windowing';
	import { t as tt, i18n, setLang, type Lang } from '../i18n.svelte';
	import Select from './Select.svelte';
	import SyncSettings from './SyncSettings.svelte';
	import UpdateSettings from './UpdateSettings.svelte';
	import { isMobile } from '../platform';
	import { ECONOMY_VIEWS } from '../economy.svelte';
	import { uiprefs, setShowBadge, setShowNews, setPromptDone, setDensity, setTextScale, setShowNumbers, setShowEconomy, setShowVault, setVaultIdle, setVaultClip, setEconomyIn, setRemindersEnabled, setAllDayTime } from '../uiprefs.svelte';
	import { testNotification } from '../reminders.svelte';
	import { vaultApi } from '../vault';
	import { refreshStatus } from '../vault.svelte';
	const ECONOMY_LABELS: Record<string, string> = { list: 'Lista', kanban: 'Kanban', calendar: 'Calendario', gantt: 'Gantt', graph: 'Graph', orbit: 'Orbit', metro: 'Metro', cork: 'Cork', road: 'Road', matrix: 'Matrix', mosaic: 'Mosaic', ridge: 'Ridge', grove: 'Grove', slot: 'Slot', stats: 'Statistiche', sidebar: 'Barra laterale' };

	const densityOptions = $derived([
		{ value: 'compact', label: tt('Compatta') },
		{ value: 'normal', label: tt('Normale') },
		{ value: 'comfy', label: tt('Comoda') }
	]);
	const idleOptions = $derived([
		{ value: '60', label: tt('1 minuto') },
		{ value: '300', label: tt('5 minuti') },
		{ value: '900', label: tt('15 minuti') },
		{ value: '3600', label: tt('1 ora') },
		{ value: '0', label: tt('Mai') }
	]);
	const clipOptions = $derived([
		{ value: '15', label: tt('15 secondi') },
		{ value: '30', label: tt('30 secondi') },
		{ value: '60', label: tt('1 minuto') },
		{ value: '0', label: tt('Mai') }
	]);
	async function toggleVault(v: boolean) {
		setShowVault(v);
		if (!v) {
			// disabilitarlo lo blocca; i dati restano al loro posto, cifrati
			await vaultApi.lock().catch(() => {});
			await refreshStatus();
			if (nav.scope === 'vault') go({ scope: 'today' });
		}
	}
	const scaleOptions = [90, 100, 110, 125].map((v) => ({ value: String(v), label: v + '%' }));

	let open = $state(false);
	let autostart = $state(false);
	let available = $state(true);

	$effect(() => {
		if (!ui.settingsOpen) return;
		untrack(() => {
			open = true;
			isEnabled().then((v) => (autostart = v)).catch(() => (available = false));
		});
	});
	$effect(() => {
		if (!open) ui.settingsOpen = false;
	});

	function wipeAll() {
		open = false;
		askConfirm({
			title: tt('Cancella tutti i dati'),
			message: tt('Sei sicuro di voler cancellare completamente tutti i dati? Verranno eliminati per sempre tutti i set di dati con i loro task, liste, gruppi, note e allegati, oltre alle preferenze locali. Le Note e il vault password restano: hanno i loro tasti qui sotto. L\'operazione non si può annullare: se vuoi conservare qualcosa, fai prima un backup.'),
			label: tt('Cancella tutto'),
			danger: true,
			run: async () => {
				try {
					await resetAllData();
				} catch (e) {
					console.error(e);
					showToast(tt('Operazione non riuscita'));
				}
			}
		});
	}

	/** Cancellazione di Note o vault: due conferme di seguito, poi solo i dati di questo dispositivo. */
	function confirmTwice(first: { title: string; message: string }, last: string, label: string, kind: 'memo' | 'vault', done: string, run: () => Promise<unknown>) {
		open = false;
		askConfirm({
			...first,
			label: tt('Continua'),
			danger: true,
			run: () => {
				// la seconda finestra si apre a chiusura avvenuta della prima
				setTimeout(() => {
					askConfirm({
						title: tt('Attenzione, attenzione!'),
						message: last,
						label,
						danger: true,
						run: async () => {
							try {
								await run();
								await invoke('news_clear', { kind }).catch((e) => console.error(e));
								showToast(done);
							} catch (e) {
								console.error(e);
								showToast(tt('Operazione non riuscita'));
							}
						}
					});
				}, 250);
			}
		});
	}

	function wipeNotes() {
		confirmTwice(
			{
				title: tt('Cancella le note'),
				message: tt('Tutte le note di questo dispositivo, cestino compreso, verranno eliminate per sempre. Se vuoi conservarle, fai prima un backup. Con la sincronizzazione attiva, quelle presenti sull\'altro dispositivo torneranno qui: per eliminarle ovunque spegni la sincronizzazione sul PC, cancellale su entrambi e poi riaccendila.')
			},
			tt('Stai per cancellare tutte le note. Non si può annullare. Sei proprio sicuro?'),
			tt('Cancella le note'),
			'memo',
			tt('Note cancellate'),
			() => memoApi.wipe()
		);
	}

	function wipeVault() {
		confirmTwice(
			{
				title: tt('Cancella il vault'),
				message: tt('Il vault password di questo dispositivo verrà eliminato per sempre, con tutte le voci, la master password e la chiave di recupero. Se vuoi conservarlo, fai prima un backup delle password o una copia dal vault. Con la sincronizzazione del vault attiva, quello presente sull\'altro dispositivo tornerà qui: per eliminarlo ovunque spegni la sincronizzazione sul PC, cancellalo su entrambi e poi riaccendila.')
			},
			tt('Stai per cancellare tutte le password. Non si può annullare. Sei proprio sicuro?'),
			tt('Cancella il vault'),
			'vault',
			tt('Vault cancellato'),
			async () => {
				await vaultApi.discard();
				await refreshStatus();
			}
		);
	}

	async function toggleAutostart(v: boolean) {
		try {
			if (v) await enable();
			else await disable();
			autostart = await isEnabled();
		} catch (e) {
			console.error(e);
			autostart = !v;
			showToast(tt("Impossibile modificare l'avvio automatico"));
		}
	}

	const themes = $derived<{ id: Theme; label: string; icon: typeof Sun }[]>([
		{ id: 'light', label: tt('Chiaro'), icon: Sun },
		{ id: 'dark', label: tt('Scuro'), icon: Moon },
		{ id: 'system', label: tt('Sistema'), icon: Monitor }
	]);
	const styleOptions = $derived(THEME_STYLES.map((s) => ({ value: s.id, label: tt(s.label) })));
	const darkOnly = $derived(isDarkOnly(theme.style));
	const languages: { value: Lang; label: string }[] = [
		{ value: 'it', label: 'Italiano' },
		{ value: 'en', label: 'English' }
	];
	const isMac = typeof navigator !== 'undefined' && /Mac/i.test(navigator.platform);
</script>

<Modal bind:open title={tt('Impostazioni')} width={880}>
	<div class="text-[13px]">
		<div class="grid items-start gap-x-10 gap-y-6 md:grid-cols-2">
			<!-- colonna sinistra: aspetto, lista, promemoria, economia -->
			<div class="space-y-6">
				<section class="space-y-3">
					<h4 class="mb-2.5 border-b border-border pb-1 text-[11.5px] font-semibold tracking-wider text-accent uppercase">{tt('Aspetto')}</h4>
					<div class="flex rounded-lg bg-hover p-0.5">
						{#each themes as th}
							<button
								class="flex h-8 flex-1 items-center justify-center gap-1.5 rounded-md text-[12.5px] font-medium disabled:opacity-40 {!darkOnly && theme.value === th.id ? 'bg-panel shadow-sm' : 'text-muted hover:text-fg'}"
								disabled={darkOnly}
								onclick={() => setTheme(th.id)}
							>
								<th.icon size={14} />{th.label}
							</button>
						{/each}
					</div>
					<div class="flex items-center gap-3">
						<div class="flex-1 font-medium">{tt('Tema')}</div>
						<div class="w-40"><Select value={theme.style} options={styleOptions} onchange={(v) => setThemeStyle(v as ThemeStyle)} /></div>
					</div>
					{#if darkOnly}<p class="text-[12px] text-muted">{tt('Questo tema è sempre scuro')}</p>{/if}
					<div class="flex items-center gap-3">
						<div class="flex-1 font-medium">{tt('Lingua')}</div>
						<div class="w-40"><Select value={i18n.lang} options={languages} onchange={(v) => setLang(v as Lang)} /></div>
					</div>
					<div class="flex items-center gap-3">
						<div class="flex-1 font-medium">{tt("Dimensione dell'interfaccia")}</div>
						<div class="w-40"><Select value={String(uiprefs.textScale)} options={scaleOptions} onchange={(v) => setTextScale(Number(v))} /></div>
					</div>
				</section>

				<section class="space-y-3">
					<h4 class="mb-2.5 border-b border-border pb-1 text-[11.5px] font-semibold tracking-wider text-accent uppercase">{tt('Lista')}</h4>
					<div class="flex items-center gap-3">
						<div class="flex-1 font-medium">{tt('Densità della lista')}</div>
						<div class="w-40"><Select value={uiprefs.density} options={densityOptions} onchange={(v) => setDensity(v as 'compact' | 'normal' | 'comfy')} /></div>
					</div>
					<div class="flex items-center gap-3">
						<div class="flex-1">
							<div class="font-medium">{tt('Numera i task nella lista')}</div>
							<div class="text-[12px] text-muted">{tt('Mostra un numero progressivo per i task dello stesso livello (i gruppi non contano).')}</div>
						</div>
						<Switch.Root
					checked={uiprefs.showNumbers}
					onCheckedChange={setShowNumbers}
					class="relative h-6 w-10 shrink-0 rounded-full bg-hover transition-colors data-[state=checked]:bg-accent disabled:opacity-40"
				>
					<Switch.Thumb class="block size-5 translate-x-0.5 rounded-full bg-white shadow transition-transform data-[state=checked]:translate-x-[18px]" />
				</Switch.Root>
					</div>
				</section>

				<section class="space-y-3">
					<h4 class="mb-2.5 border-b border-border pb-1 text-[11.5px] font-semibold tracking-wider text-accent uppercase">{tt('Promemoria')}</h4>
					<div class="flex items-center gap-3">
						<div class="flex-1">
							<div class="font-medium">{tt('Notifiche dei promemoria')}</div>
							<div class="text-[12px] text-muted">{isMobile ? tt('Una notifica di sistema all\'ora del promemoria dei task, anche con toodly chiusa.') : tt('Una notifica di sistema all\'ora del promemoria dei task (finché toodly è in esecuzione, anche nel tray).')}</div>
						</div>
						<Switch.Root
					checked={uiprefs.remindersEnabled}
					onCheckedChange={setRemindersEnabled}
					class="relative h-6 w-10 shrink-0 rounded-full bg-hover transition-colors data-[state=checked]:bg-accent disabled:opacity-40"
				>
					<Switch.Thumb class="block size-5 translate-x-0.5 rounded-full bg-white shadow transition-transform data-[state=checked]:translate-x-[18px]" />
				</Switch.Root>
					</div>
					<div class="flex items-center gap-3">
						<div class="flex-1 text-[12.5px]">{tt('Ora predefinita per i task senza orario')}</div>
						<input type="time" class="field w-28" value={uiprefs.allDayTime} onchange={(e) => setAllDayTime(e.currentTarget.value)} />
						<button class="btn" onclick={testNotification}>{tt('Prova')}</button>
					</div>
					<div class="flex items-center gap-3">
						<div class="flex-1">
							<div class="font-medium">{tt('Novità dalla sincronizzazione')}</div>
							<div class="text-[12px] text-muted">{isMobile ? tt("Un avviso quando dal PC arrivano todo, note o password nuovi o cambiati, e il loro numero sull'icona dell'app finché non li hai visti. Il numero dipende dalle notifiche di Android: devono essere consentite.") : tt("Un avviso quando da un altro dispositivo arrivano todo, note o password nuovi o cambiati, e il loro numero (con il «+») sulle icone della barra delle applicazioni e del tray finché non li hai visti.")}</div>
						</div>
						<Switch.Root
							checked={uiprefs.showNews}
							onCheckedChange={setShowNews}
							class="relative h-6 w-10 shrink-0 rounded-full bg-hover transition-colors data-[state=checked]:bg-accent disabled:opacity-40"
						>
							<Switch.Thumb class="block size-5 translate-x-0.5 rounded-full bg-white shadow transition-transform data-[state=checked]:translate-x-[18px]" />
						</Switch.Root>
					</div>
					{#if !isMobile}
					<div class="flex items-center gap-3">
						<div class="flex-1">
							<div class="font-medium">{tt("Contatore sull'icona")}</div>
							<div class="text-[12px] text-muted">{tt("Un cerchietto sull'icona nella barra delle applicazioni con i task scaduti e quelli di oggi, di tutti i set di dati.")}</div>
						</div>
						<Switch.Root
							checked={uiprefs.showBadge}
							onCheckedChange={setShowBadge}
							class="relative h-6 w-10 shrink-0 rounded-full bg-hover transition-colors data-[state=checked]:bg-accent disabled:opacity-40"
						>
							<Switch.Thumb class="block size-5 translate-x-0.5 rounded-full bg-white shadow transition-transform data-[state=checked]:translate-x-[18px]" />
						</Switch.Root>
					</div>
					{/if}
				</section>

				<section class="space-y-3">
					<h4 class="mb-2.5 border-b border-border pb-1 text-[11.5px] font-semibold tracking-wider text-accent uppercase">{tt('Vault password')}</h4>
					<div class="flex items-center gap-3">
						<div class="flex-1">
							<div class="font-medium">{tt('Gestore di password')}</div>
							<div class="text-[12px] text-muted">{tt('Un vault cifrato con una password master che non lascia mai questo computer. Compare nella barra laterale.')}</div>
						</div>
						<Switch.Root
							checked={uiprefs.showVault}
							onCheckedChange={toggleVault}
							class="relative h-6 w-10 shrink-0 rounded-full bg-hover transition-colors data-[state=checked]:bg-accent disabled:opacity-40"
						>
							<Switch.Thumb class="block size-5 translate-x-0.5 rounded-full bg-white shadow transition-transform data-[state=checked]:translate-x-[18px]" />
						</Switch.Root>
					</div>
					{#if uiprefs.showVault}
						<div class="flex items-center gap-3">
							<div class="flex-1 font-medium">{tt('Blocca dopo inattività')}</div>
							<div class="w-40"><Select value={String(uiprefs.vaultIdle)} options={idleOptions} onchange={(v) => setVaultIdle(Number(v))} /></div>
						</div>
						<div class="flex items-center gap-3">
							<div class="flex-1">
								<div class="font-medium">{tt('Svuota gli appunti dopo')}</div>
								<div class="text-[12px] text-muted">{tt('Dopo aver copiato una password o un codice.')}</div>
							</div>
							<div class="w-40"><Select value={String(uiprefs.vaultClip)} options={clipOptions} onchange={(v) => setVaultClip(Number(v))} /></div>
						</div>
					{/if}
				</section>

				<section class="space-y-3">
					<h4 class="mb-2.5 border-b border-border pb-1 text-[11.5px] font-semibold tracking-wider text-accent uppercase">{tt('Economia')}</h4>
					<div class="flex items-center gap-3">
						<div class="flex-1">
							<div class="font-medium">{tt('Economia')}</div>
							<div class="text-[12px] text-muted">{tt('Costo uomo, spese e ricavi stimati (IVA compresa) per task, totali sui gruppi e la vista Budget.')}</div>
						</div>
						<Switch.Root
					checked={uiprefs.showEconomy}
					onCheckedChange={setShowEconomy}
					class="relative h-6 w-10 shrink-0 rounded-full bg-hover transition-colors data-[state=checked]:bg-accent disabled:opacity-40"
				>
					<Switch.Thumb class="block size-5 translate-x-0.5 rounded-full bg-white shadow transition-transform data-[state=checked]:translate-x-[18px]" />
				</Switch.Root>
					</div>
					{#if uiprefs.showEconomy}
						<div>
							<div class="font-medium">{tt('Dove mostrare gli importi')}</div>
							<div class="mb-2 text-[12px] text-muted">{tt('La vista Budget è sempre disponibile. Qui scegli le altre viste in cui compaiono chip, totali e margini.')}</div>
							<div class="grid grid-cols-2 gap-x-4 gap-y-1.5 lg:grid-cols-3">
								{#each ECONOMY_VIEWS as v (v)}
									<label class="flex cursor-pointer items-center gap-2 text-[12.5px]">
										<input type="checkbox" class="size-3.5 accent-[var(--accent)]" checked={!uiprefs.economyOff.includes(v)} onchange={(e) => setEconomyIn(v, e.currentTarget.checked)} />
										{tt(ECONOMY_LABELS[v])}
									</label>
								{/each}
							</div>
						</div>
					{/if}
				</section>

				<section class="space-y-3">
					<h4 class="mb-2.5 border-b border-border pb-1 text-[11.5px] font-semibold tracking-wider text-accent uppercase">{tt('Prompt')}</h4>
					<div class="flex items-center gap-3">
						<div class="flex-1">
							<div class="font-medium">{tt('Includi le sotto-attività completate')}</div>
							<div class="text-[12px] text-muted">{tt('In «Crea prompt» di default ci sono solo le sotto-attività da fare. Se attivo ci sono tutte, con una casella Markdown: [ ] da fare, [x] fatta.')}</div>
						</div>
						<Switch.Root
							checked={uiprefs.promptDone}
							onCheckedChange={setPromptDone}
							class="relative h-6 w-10 shrink-0 rounded-full bg-hover transition-colors data-[state=checked]:bg-accent disabled:opacity-40"
						>
							<Switch.Thumb class="block size-5 translate-x-0.5 rounded-full bg-white shadow transition-transform data-[state=checked]:translate-x-[18px]" />
						</Switch.Root>
					</div>
				</section>
			</div>

			<!-- colonna destra: sistema, scorciatoie, dati -->
			<div class="space-y-6">
{#if !isMobile}
				<section class="space-y-3">
					<h4 class="mb-2.5 border-b border-border pb-1 text-[11.5px] font-semibold tracking-wider text-accent uppercase">{tt('Sistema')}</h4>
					<div class="flex items-center gap-3">
						<div class="flex-1">
							<div class="font-medium">{tt("Avvia toodly all'avvio del sistema")}</div>
							<div class="text-[12px] text-muted">{available ? tt("All'avvio ripristina le finestre aperte, oppure resta nel tray.") : tt('Non disponibile in questo ambiente.')}</div>
						</div>
						<Switch.Root
					checked={autostart}
					disabled={!available}
					onCheckedChange={toggleAutostart}
					class="relative h-6 w-10 shrink-0 rounded-full bg-hover transition-colors data-[state=checked]:bg-accent disabled:opacity-40"
				>
					<Switch.Thumb class="block size-5 translate-x-0.5 rounded-full bg-white shadow transition-transform data-[state=checked]:translate-x-[18px]" />
				</Switch.Root>
					</div>
					<div class="flex items-center gap-3">
						<div class="flex-1">
							<div class="font-medium">{tt('Guida introduttiva')}</div>
							<div class="text-[12px] text-muted">{tt('Rivedi il breve tour delle funzioni principali.')}</div>
						</div>
						<button class="btn" onclick={() => { ui.settingsOpen = false; ui.tourOpen = true; }}>{tt('Mostra')}</button>
					</div>
				</section>
{/if}

{#if !isMobile}
				<section class="space-y-3">
					<h4 class="mb-2.5 border-b border-border pb-1 text-[11.5px] font-semibold tracking-wider text-accent uppercase">{tt('Scorciatoie')}</h4>
					<dl class="space-y-1.5">
						<div class="flex justify-between"><dt>{tt('Quick Add (globale)')}</dt><dd><kbd class="rounded border border-border bg-hover px-1.5 py-0.5 text-[11.5px]">{isMac ? '⌘' : 'Ctrl'} + Shift + {tt('Spazio')}</kbd></dd></div>
						<div class="flex justify-between"><dt>{tt('Nuova finestra')}</dt><dd><kbd class="rounded border border-border bg-hover px-1.5 py-0.5 text-[11.5px]">{isMac ? '⌘' : 'Ctrl'} + N</kbd></dd></div>
						<div class="flex justify-between"><dt>{tt('Chiudi il pannello di dettaglio')}</dt><dd><kbd class="rounded border border-border bg-hover px-1.5 py-0.5 text-[11.5px]">Esc</kbd></dd></div>
					</dl>
					<div class="flex items-center gap-3">
						<div class="flex-1">
							<div class="font-medium">{tt('Scorciatoie da tastiera')}</div>
							<div class="text-[12px] text-muted">{tt('Elenco dei comandi da tastiera (anche con ?).')}</div>
						</div>
						<button class="btn" onclick={() => { ui.settingsOpen = false; ui.shortcutsOpen = true; }}>{tt('Mostra')}</button>
					</div>
				</section>
{/if}

				<section class="space-y-3">
					<h4 class="mb-2.5 border-b border-border pb-1 text-[11.5px] font-semibold tracking-wider text-accent uppercase">{tt('Dati')}</h4>
					{#if !isMobile}
					<div class="flex items-center gap-3">
						<div class="flex-1">
							<div class="font-medium">{tt('Backup e ripristino')}</div>
							<div class="text-[12px] text-muted">{tt('Todo, password, note e dati dell\'app, anche in automatico.')}</div>
						</div>
						<button class="btn" onclick={() => { open = false; ui.backupOpen = true; }}><Archive size={14} />{tt('Gestisci…')}</button>
					</div>
					{/if}
					<div class="flex items-center gap-3">
						<div class="flex-1">
							<div class="font-medium">{tt('Set di dati')}</div>
							<div class="text-[12px] text-muted">{tt('Set di dati, esportazione e importazione (zip).')}</div>
						</div>
						<button class="btn" onclick={() => { open = false; ui.dataOpen = true; }}><Database size={14} />{tt('Gestisci…')}</button>
					</div>
					<div class="flex items-center gap-3">
						<div class="flex-1">
							<div class="font-medium text-p3">{tt('Cancella tutti i dati')}</div>
							<div class="text-[12px] text-muted">{tt('Elimina definitivamente tutti i set, i task, gli allegati e le preferenze.')}</div>
						</div>
						<button class="btn text-p3" onclick={wipeAll}><Eraser size={14} />{tt('Cancella…')}</button>
					</div>
					<div class="flex items-center gap-3">
						<div class="flex-1">
							<div class="font-medium text-p3">{tt('Cancella le note')}</div>
							<div class="text-[12px] text-muted">{tt('Elimina definitivamente le note di questo dispositivo.')}</div>
						</div>
						<button class="btn text-p3" onclick={wipeNotes}><Eraser size={14} />{tt('Cancella…')}</button>
					</div>
					<div class="flex items-center gap-3">
						<div class="flex-1">
							<div class="font-medium text-p3">{tt('Cancella il vault')}</div>
							<div class="text-[12px] text-muted">{tt('Elimina definitivamente il vault password di questo dispositivo.')}</div>
						</div>
						<button class="btn text-p3" onclick={wipeVault}><Eraser size={14} />{tt('Cancella…')}</button>
					</div>
				</section>

				<SyncSettings active={open} />

				<section class="flex flex-col items-start gap-2">
					<h4 class="mb-0.5 w-full border-b border-border pb-1 text-[11.5px] font-semibold tracking-wider text-accent uppercase">{tt('Applicazione')}</h4>
					<button class="btn" onclick={() => { open = false; ui.aboutOpen = true; }}><Info size={14} />{tt('Informazioni')}</button>
					{#if !isMobile}
					<UpdateSettings />
					<button class="btn text-p3" onclick={() => quitApp()}><Power size={14} />{tt('Esci da toodly')}</button>
					<p class="text-[12px] text-muted">{tt("Alla chiusura dell'ultima finestra toodly chiede se uscire o restare nel tray.")}</p>
					{/if}
				</section>
			</div>
		</div>
	</div>
</Modal>
