/** Disegno dei tratti su canvas (schermo, miniatura esportata). */
import type { DrawPart, Stroke } from './memodoc';

export function paintSegment(g: CanvasRenderingContext2D, s: Stroke, i: number) {
	const p = s.p;
	const n = p.length / 3;
	const x = (k: number) => p[k * 3];
	const y = (k: number) => p[k * 3 + 1];
	const a = Math.max(0, i - 2);
	const b = Math.max(0, i - 1);
	g.lineWidth = s.w * (0.45 + 1.1 * p[i * 3 + 2]);
	g.beginPath();
	g.moveTo((x(a) + x(b)) / 2, (y(a) + y(b)) / 2);
	g.quadraticCurveTo(x(b), y(b), (x(b) + x(i)) / 2, (y(b) + y(i)) / 2);
	if (i === n - 1) g.lineTo(x(i) + 0.01, y(i));
	g.stroke();
}

export function paintStroke(g: CanvasRenderingContext2D, s: Stroke, ink: string) {
	g.strokeStyle = s.c === 'ink' ? ink : s.c;
	const n = s.p.length / 3;
	if (s.h) {
		// l'evidenziatore è un tratto unico, altrimenti i pezzi sovrapposti si scurirebbero
		g.globalAlpha = 0.35;
		g.lineWidth = s.w;
		g.beginPath();
		g.moveTo(s.p[0], s.p[1]);
		for (let i = 0; i < n; i++) g.lineTo(s.p[i * 3] + (i ? 0 : 0.01), s.p[i * 3 + 1]);
		g.stroke();
		g.globalAlpha = 1;
		return;
	}
	for (let i = 0; i < n; i++) paintSegment(g, s, i);
}

/** Il disegno come PNG su fondo bianco (per esportare). */
export function drawingPng(d: DrawPart, scale = 2): string | null {
	const c = document.createElement('canvas');
	c.width = d.w * scale;
	c.height = d.h * scale;
	const g = c.getContext('2d');
	if (!g) return null;
	g.fillStyle = '#ffffff';
	g.fillRect(0, 0, c.width, c.height);
	g.scale(scale, scale);
	g.lineCap = g.lineJoin = 'round';
	for (const s of d.s) paintStroke(g, s, '#17171c');
	return c.toDataURL('image/png');
}
