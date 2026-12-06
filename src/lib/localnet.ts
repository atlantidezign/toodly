/**
 * Android 17+: per collegarsi al PC in rete locale serve il permesso `ACCESS_LOCAL_NETWORK`.
 * Il ponte `ToodlyLocalNet` sta in MainActivity (vedi scripts/android-setup.mjs); altrove non esiste.
 */
interface LocalNetBridge {
	granted(): boolean;
	answered(): boolean;
	request(): void;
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
