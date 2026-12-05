/**
 * Preferenze salvate anche su file (`src-tauri/src/prefs.rs`): il localStorage della webview può non
 * arrivare su disco se l'app viene chiusa. Fuori da Tauri queste funzioni non fanno nulla.
 */
import { invoke } from '@tauri-apps/api/core';

export type FilePrefKey = 'vault-view' | 'sync-every';

export async function loadFilePref(key: FilePrefKey): Promise<string | null> {
	try {
		const v = await invoke<string | null>('get_local_pref', { key });
		return typeof v === 'string' ? v : null;
	} catch {
		return null;
	}
}

export function saveFilePref(key: FilePrefKey, value: string): void {
	try {
		void invoke('set_local_pref', { key, value }).catch((e) => console.error(e));
	} catch (e) {
		console.error(e);
	}
}
