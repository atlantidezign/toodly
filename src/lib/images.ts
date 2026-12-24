/** Immagini dentro le note: ridotte prima di salvarle, così viaggiano senza pesare. */

const load = (src: string) =>
	new Promise<HTMLImageElement>((ok, ko) => {
		const i = new Image();
		i.onload = () => ok(i);
		i.onerror = () => ko(new Error('BAD_IMAGE'));
		i.src = src;
	});

const dataUrl = (f: Blob) =>
	new Promise<string>((ok, ko) => {
		const r = new FileReader();
		r.onload = () => ok(String(r.result));
		r.onerror = () => ko(r.error);
		r.readAsDataURL(f);
	});

async function resize(src: string, max: number, quality: number): Promise<string> {
	const img = await load(src);
	const k = Math.min(1, max / Math.max(img.naturalWidth, img.naturalHeight));
	const c = document.createElement('canvas');
	c.width = Math.max(1, Math.round(img.naturalWidth * k));
	c.height = Math.max(1, Math.round(img.naturalHeight * k));
	const g = c.getContext('2d')!;
	g.drawImage(img, 0, 0, c.width, c.height);
	// webp tiene la trasparenza degli screenshot ed è piccolo; dove non c'è si ripiega sul jpeg
	const webp = c.toDataURL('image/webp', quality);
	if (webp.startsWith('data:image/webp')) return webp;
	g.globalCompositeOperation = 'destination-over';
	g.fillStyle = '#ffffff';
	g.fillRect(0, 0, c.width, c.height);
	return c.toDataURL('image/jpeg', quality);
}

export async function shrinkImage(file: Blob): Promise<string> {
	const src = await dataUrl(file);
	// le immagini già piccole restano come sono
	if (file.size < 150_000 && /^data:image\/(png|jpeg|webp|gif)/.test(src)) return src;
	return resize(src, 1600, 0.82);
}

const thumbs = new Map<string, string>();
export async function thumbnail(src: string): Promise<string | null> {
	const key = src.length + src.slice(-48);
	let v = thumbs.get(key);
	if (!v) {
		try {
			v = await resize(src, 240, 0.7);
		} catch {
			return null;
		}
		thumbs.set(key, v);
	}
	return v;
}
