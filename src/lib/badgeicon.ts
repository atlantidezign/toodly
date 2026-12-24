/** Disegno dei cerchietti con il numero (sempre nel viola di toodly) sulle icone del desktop. */
import { Image } from '@tauri-apps/api/image';
import { TrayIcon } from '@tauri-apps/api/tray';
import { trayText } from './newslogic';

const PURPLE = '#6b3fa0';
export const OVERLAY = 64;
const TRAY = 32;

function canvas(size: number): CanvasRenderingContext2D {
	const c = document.createElement('canvas');
	c.width = c.height = size;
	return c.getContext('2d')!;
}
const pixels = (g: CanvasRenderingContext2D) => new Uint8Array(g.getImageData(0, 0, g.canvas.width, g.canvas.height).data.buffer);

function circle(g: CanvasRenderingContext2D, x: number, y: number, r: number) {
	g.beginPath();
	g.arc(x, y, r, 0, Math.PI * 2);
	g.fill();
}
function text(g: CanvasRenderingContext2D, s: string, x: number, y: number, px: number) {
	g.fillStyle = '#ffffff';
	g.textAlign = 'center';
	g.textBaseline = 'middle';
	g.font = `700 ${px}px "Segoe UI", system-ui, sans-serif`;
	g.fillText(s, x, y);
}

/** Cerchietto intero, da sovrapporre all'icona nella barra delle applicazioni di Windows. */
export function drawOverlay(s: string): Uint8Array {
	const g = canvas(OVERLAY);
	g.fillStyle = PURPLE;
	circle(g, OVERLAY / 2, OVERLAY / 2, OVERLAY / 2 - 1);
	text(g, s, OVERLAY / 2, OVERLAY / 2 + 2, s.length === 1 ? 42 : s.length === 2 ? 36 : 28);
	return pixels(g);
}

/** Icona del tray: il logo con il cerchietto in basso a destra (il tray non ha una sovrapposizione propria). */
export function drawTray(logo: CanvasImageSource, s: string): Uint8Array {
	const g = canvas(TRAY);
	g.imageSmoothingQuality = 'high';
	g.drawImage(logo, 0, 0, TRAY, TRAY);
	if (s) {
		const r = 9.5;
		const at = TRAY - r;
		// il logo è viola come il cerchietto: un bordo trasparente li separa, su barre chiare e scure
		g.globalCompositeOperation = 'destination-out';
		circle(g, at, at, r + 1.5);
		g.globalCompositeOperation = 'source-over';
		g.fillStyle = PURPLE;
		circle(g, at, at, r);
		text(g, s, at, at + 1, s.length === 1 ? 17 : 13);
	}
	return pixels(g);
}

let logo: Promise<HTMLImageElement> | undefined;
function loadLogo(): Promise<HTMLImageElement> {
	logo ??= (async () => {
		const img = document.createElement('img');
		img.src = '/logo.png';
		await img.decode();
		return img;
	})();
	logo.catch(() => (logo = undefined));
	return logo;
}

/** Finché non c'è mai stato un numero, l'icona originale non si tocca. */
let shown = '';
let queue: Promise<void> = Promise.resolve();
export function setTrayBadge(news: number, tooltip: string): Promise<void> {
	queue = queue.then(async () => {
		const s = trayText(news);
		if (!s && !shown) return;
		try {
			const tray = await TrayIcon.getById('toodly-tray');
			if (!tray) return;
			await tray.setTooltip(tooltip);
			if (s === shown) return;
			await tray.setIcon(await Image.new(drawTray(await loadLogo(), s), TRAY, TRAY));
			shown = s;
		} catch (e) {
			console.error(e);
		}
	});
	return queue;
}
