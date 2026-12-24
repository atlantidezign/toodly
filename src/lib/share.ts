/** «Condividi → toodly» (Android): ponte `ToodlyShare`, aggiunto da `scripts/android-setup.mjs`. */

export interface Shared {
	title?: string;
	text?: string;
	/** immagini come data URL, già ridotte */
	images?: string[];
}

/** Titolo e Markdown della nota da creare. */
export function seedFromShared(s: Shared): { title: string; md: string } | null {
	const title = (s.title ?? '').trim();
	const text = (s.text ?? '').trim();
	const images = (s.images ?? []).filter((x) => x.startsWith('data:image/'));
	const md = [text, ...images.map((x) => `![](${x})`)].filter(Boolean).join('\n\n');
	return title || md ? { title: title.slice(0, 200), md } : null;
}

/** Ciò che è in attesa di essere trasformato in nota; lo si prende una volta sola. */
export function takeShared(): { title: string; md: string } | null {
	try {
		const raw = (globalThis as { ToodlyShare?: { take(): string } }).ToodlyShare?.take();
		return raw ? seedFromShared(JSON.parse(raw) as Shared) : null;
	} catch (e) {
		console.error(e);
		return null;
	}
}
