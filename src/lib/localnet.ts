/**
 * Android 17+: per collegarsi al PC in rete locale serve il permesso `ACCESS_LOCAL_NETWORK`.
 * Il ponte `ToodlyLocalNet` sta in MainActivity (vedi scripts/android-setup.mjs); altrove non esiste.
 */
interface LocalNetBridge {
	granted(): boolean;
	answered(): boolean;
	request(): void;
	/** assente negli APK preparati prima della ricerca del PC in rete */
	multicast?(on: boolean): void;
}

/** Android: lascia arrivare le risposte mDNS mentre si cerca il PC. Ogni `true` va chiuso con un `false`. */
export function holdMulticast(on: boolean): void {
	try {
		(globalThis as { ToodlyLocalNet?: LocalNetBridge }).ToodlyLocalNet?.multicast?.(on);
	} catch {
		/* non disponibile: restano gli indirizzi già noti */
	}
}

let asked = false;

/** `true` se si può usare la rete locale. Senza `manual` la richiesta compare al massimo una volta per avvio. */
export async function ensureLocalNetwork(manual: boolean): Promise<boolean> {
	const bridge = (globalThis as { ToodlyLocalNet?: LocalNetBridge }).ToodlyLocalNet;
	if (!bridge || bridge.granted()) return true;
	if (!manual && asked) return false;
	asked = true;
	bridge.request();
	for (let i = 0; i < 480 && !bridge.answered(); i++) await new Promise((r) => setTimeout(r, 250));
	return bridge.granted();
}
