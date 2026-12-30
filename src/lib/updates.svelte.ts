/**
 * Controllo e installazione degli aggiornamenti (solo desktop, vedi src-tauri/src/update.rs).
 * Lo stato sta qui, fuori dalle Impostazioni: chiudendole non si perde e l'avviso in basso continua.
 */
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { t } from './i18n.svelte';

type Check = {
	status: 'available' | 'up-to-date' | 'none' | 'offline' | 'error';
	version: string | null;
	url: string | null;
	error: string | null;
	blocker: 'NO_KEY' | 'LINUX_PACKAGE' | null;
};

export const updates = $state<{
	checking: boolean;
	result: Check | null;
	/** Installazione in corso, anche se avviata da un'altra finestra. */
	busy: 'downloading' | 'installing' | null;
	percent: number | null;
	failure: string;
}>({ checking: false, result: null, busy: null, percent: null, failure: '' });

export async function checkForUpdates() {
	if (updates.checking || updates.busy) return;
	updates.checking = true;
	updates.failure = '';
	try {
		updates.result = await invoke<Check>('update_check');
	} catch (e) {
		updates.result = { status: 'error', version: null, url: null, error: String(e), blocker: null };
	} finally {
		updates.checking = false;
	}
}

/** Se riesce, toodly si chiude e riparte aggiornato. */
export async function installUpdate() {
	if (updates.busy) return;
	updates.busy = 'downloading';
	updates.percent = null;
	updates.failure = '';
	try {
		await invoke('update_install');
	} catch (e) {
		updates.busy = null;
		updates.failure = installError(String(e));
	}
}

export function installError(code: string): string {
	if (code === 'NO_UPDATE') return t('La release più recente non ha ancora i file firmati per questo computer.');
	if (code === 'BUSY') return t('Un aggiornamento è già in corso.');
	return t('Aggiornamento non riuscito: {x}').replace('{x}', code);
}

export function updateStatusText(c: Check): string {
	switch (c.status) {
		case 'available':
			return t('È disponibile la versione {v}.').replace('{v}', c.version ?? '');
		case 'up-to-date':
			return t('toodly è aggiornato.');
		case 'none':
			return t('Nessuna versione pubblicata.');
		case 'offline':
			return t('Impossibile contattare GitHub: controlla la connessione.');
		default:
			if (c.error === 'RATE_LIMIT') return t('GitHub sta limitando le richieste: riprova tra qualche minuto.');
			return t('Controllo non riuscito: {x}').replace('{x}', c.error ?? '');
	}
}

/** Riceve l'avanzamento dello scaricamento; restituisce la funzione per smettere. */
export function startUpdateProgress(): () => void {
	const unlisten = listen<{ state: 'downloading' | 'installing' | 'failed'; percent: number | null }>('update-progress', ({ payload }) => {
		updates.busy = payload.state === 'failed' ? null : payload.state;
		updates.percent = payload.percent;
	}).catch(() => undefined);
	return () => void unlisten.then((f) => f?.());
}
