/**
 * Piattaforma: su Android (o con `?mobile=1` / `localStorage['toodly.forceMobile']='1'`, utile per provare
 * l'interfaccia del telefono dal PC) si usa la shell mobile «companion» (docs/DEVELOPER.md §10).
 */
function forced(): boolean {
	try {
		if (new URLSearchParams(location.search).get('mobile') === '1') return true;
		return localStorage.getItem('toodly.forceMobile') === '1';
	} catch {
		return false;
	}
}

export const isMobile: boolean = typeof navigator !== 'undefined' && (/Android|iPhone|iPad/i.test(navigator.userAgent) || forced());

/** Viste disponibili sul telefono (le altre sono pensate per schermo grande e mouse). */
export const MOBILE_MODES = ['list', 'kanban', 'calendar'] as const;

/**
 * Android: nasconde l'app da screenshot e anteprima delle app recenti (FLAG_SECURE). Il ponte `ToodlySecure`
 * è aggiunto da `scripts/android-setup.mjs`; altrove non esiste e la chiamata non fa nulla.
 */
export function setSecureScreen(on: boolean): void {
	try {
		(window as unknown as { ToodlySecure?: { set(on: boolean): void } }).ToodlySecure?.set(on);
	} catch {
		/* non disponibile */
	}
}
