/** Logica pura delle note (senza Tauri né DOM, così si prova da sola): corpo a blocchi, testo, miniatura, ordinamento. */

/** Un tratto: punti in fila `x, y, pressione`. */
export interface Stroke {
	c: string;
	w: number;
	/** evidenziatore */
	h?: 1;
	p: number[];
}
export interface TextPart {
	t: 'md';
	id: string;
	md: string;
}
export interface DrawPart {
	t: 'draw';
	id: string;
	/** dimensioni logiche: il disegno si riduce se la finestra è più stretta */
	w: number;
	h: number;
	s: Stroke[];
}
export type Part = TextPart | DrawPart;

let seq = 0;
export const partId = () => 'p' + Date.now().toString(36) + (seq++).toString(36);
export const textPart = (md = ''): TextPart => ({ t: 'md', id: partId(), md });

/** Sempre almeno un blocco; un corpo illeggibile diventa testo, così non si perde. */
export function parseBody(body: string): Part[] {
	if (!body) return [textPart()];
	try {
		const raw = (JSON.parse(body) as { blocks?: unknown }).blocks;
		if (!Array.isArray(raw)) return [textPart(body)];
		const out: Part[] = [];
		for (const b of raw as { t?: string; md?: unknown; w?: unknown; h?: unknown; s?: unknown }[]) {
			if (b?.t === 'md') out.push(textPart(String(b.md ?? '')));
			else if (b?.t === 'draw' && Array.isArray(b.s)) out.push({ t: 'draw', id: partId(), w: Number(b.w) || 600, h: Number(b.h) || 220, s: b.s as Stroke[] });
		}
		return out.length ? out : [textPart()];
	} catch {
		return [textPart(body)];
	}
}

/** Forma salvata: senza blocchi vuoti, testi vicini uniti, senza gli identificativi (servono solo a schermo). */
export function serializeBody(parts: Part[]): string {
	const out: (Omit<TextPart, 'id'> | Omit<DrawPart, 'id'>)[] = [];
	for (const p of parts) {
		if (p.t === 'draw') {
			if (p.s.length) out.push({ t: 'draw', w: p.w, h: p.h, s: p.s });
			continue;
		}
		const md = p.md.replace(/\s+$/, '');
		if (!md.trim()) continue;
		const last = out[out.length - 1];
		if (last?.t === 'md') last.md += '\n\n' + md;
		else out.push({ t: 'md', md });
	}
	return out.length ? JSON.stringify({ blocks: out }) : '';
}

const IMAGE = /!\[([^\]]*)\]\((data:[^)\s]+|[^)\s]+)(\s+"[^"]*")?\)/g;

/** Testo leggibile di un Markdown, su una riga. */
export function plainText(md: string): string {
	return md
		.replace(IMAGE, '$1')
		.replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
		.replace(/^\s*(```|~~~).*$/gm, '')
		.replace(/^\s*\|?[\s:|-]{3,}\|?\s*$/gm, '')
		.replace(/^\s*(#{1,6}|>|[-*+]|\d+[.)])\s+/gm, '')
		.replace(/^\[[ xX]\]\s*/gm, '')
		.replace(/(\*\*|__|~~|`)/g, '')
		.replace(/(^|[\s(])[*_](\S[^*_]*?)[*_](?=[\s).,;:!?]|$)/g, '$1$2')
		.replace(/\\([\\`*_{}[\]()#+\-.!<>|~])/g, '$1')
		.replace(/&nbsp;/g, ' ')
		.replace(/&lt;/g, '<')
		.replace(/&gt;/g, '>')
		.replace(/&amp;/g, '&')
		.replace(/\|/g, ' ')
		.replace(/\s+/g, ' ')
		.trim();
}

export const bodyText = (parts: Part[]) =>
	parts
		.map((p) => (p.t === 'md' ? plainText(p.md) : ''))
		.filter(Boolean)
		.join(' ');

/** La prima immagine incorporata, se c'è. */
export function firstImage(parts: Part[]): string | null {
	for (const p of parts) {
		if (p.t !== 'md') continue;
		for (const m of p.md.matchAll(IMAGE)) if (m[2].startsWith('data:image/')) return m[2];
	}
	return null;
}

export interface Preview {
	md?: string;
	/** immagine ridotta */
	img?: string;
	d?: { w: number; h: number; s: Stroke[] };
}

const PREVIEW_CHARS = 500;
const PREVIEW_POINTS = 600;

/** Miniatura leggera: l'inizio del testo, il primo disegno semplificato e (se data) un'immagine già ridotta. */
export function makePreview(parts: Part[], thumb?: string | null): Preview {
	const out: Preview = {};
	const md = parts
		.map((p) => (p.t === 'md' ? p.md.replace(IMAGE, '') : ''))
		.join('\n\n')
		.trim();
	if (md) out.md = md.slice(0, PREVIEW_CHARS);
	const d = parts.find((p): p is DrawPart => p.t === 'draw' && p.s.length > 0);
	if (d) {
		const total = d.s.reduce((n, s) => n + s.p.length / 3, 0);
		const step = Math.max(1, Math.ceil(total / PREVIEW_POINTS));
		out.d = {
			w: d.w,
			h: d.h,
			s: d.s.map((s) => {
				const p: number[] = [];
				const n = s.p.length / 3;
				for (let i = 0; i < n; i += step) p.push(Math.round(s.p[i * 3]), Math.round(s.p[i * 3 + 1]), 0);
				if ((n - 1) % step) p.push(Math.round(s.p[s.p.length - 3]), Math.round(s.p[s.p.length - 2]), 0);
				return { c: s.c, w: s.w, ...(s.h ? { h: 1 as const } : {}), p };
			})
		};
	}
	if (thumb) out.img = thumb;
	return out;
}

export function parsePreview(s: string): Preview {
	try {
		return (JSON.parse(s) as Preview) ?? {};
	} catch {
		return {};
	}
}

/** Attributo `d` di un tratto, per la miniatura SVG. */
export function strokePath(s: Stroke): string {
	let d = '';
	for (let i = 0; i + 1 < s.p.length; i += 3) d += `${i ? 'L' : 'M'}${s.p[i]} ${s.p[i + 1]}`;
	return s.p.length === 3 ? d + 'h.1' : d;
}

export const isEmptyNote = (title: string, parts: Part[]) => !title.trim() && !serializeBody(parts);

/** Il tratto passa a meno di `r` dal punto? (per la gomma) */
export function strokeHit(s: Stroke, x: number, y: number, r: number): boolean {
	const near = r + s.w / 2;
	for (let i = 0; i + 1 < s.p.length; i += 3) {
		const ax = s.p[Math.max(0, i - 3)];
		const ay = s.p[Math.max(1, i - 2)];
		const bx = s.p[i];
		const by = s.p[i + 1];
		const dx = bx - ax;
		const dy = by - ay;
		const len = dx * dx + dy * dy;
		const k = len ? Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / len)) : 0;
		if (Math.hypot(ax + k * dx - x, ay + k * dy - y) < near) return true;
	}
	return false;
}

export type MemoSort = 'd-' | 'd+' | 't+' | 't-';

export function sortNotes<T extends { modified_at: string }>(list: T[], sort: MemoSort, title: (n: T) => string, lang: string): T[] {
	const dir = sort[1] === '+' ? 1 : -1;
	const collator = new Intl.Collator(lang, { numeric: true, sensitivity: 'base' });
	return [...list].sort((a, b) => dir * (sort[0] === 'd' ? a.modified_at.localeCompare(b.modified_at) : collator.compare(title(a), title(b))));
}

const fold = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();

/** Tutte le parole cercate compaiono nel titolo o nel testo (senza badare ad accenti e maiuscole). */
export function matchesQuery(title: string, text: string, q: string): boolean {
	const hay = fold(title + ' ' + text);
	return fold(q)
		.split(/\s+/)
		.filter(Boolean)
		.every((w) => hay.includes(w));
}

/** Il pezzo di testo attorno alla prima parola trovata. */
export function snippet(text: string, q: string, len = 140): string {
	const word = fold(q).split(/\s+/).filter(Boolean)[0];
	let at = 0;
	if (word) {
		const i = fold(text).indexOf(word);
		if (i > 30) at = text.lastIndexOf(' ', i - 20) + 1;
	}
	return (at ? '… ' : '') + text.slice(at, at + len);
}

/** La nota come Markdown; i disegni diventano immagini se `draw` sa produrle. */
export function toMarkdown(title: string, parts: Part[], draw: (d: DrawPart) => string | null = () => null): string {
	const out: string[] = [];
	if (title.trim()) out.push('# ' + title.trim());
	for (const p of parts) {
		if (p.t === 'md') {
			if (p.md.trim()) out.push(p.md.trim());
		} else if (p.s.length) {
			const src = draw(p);
			if (src) out.push(`![](${src})`);
		}
	}
	return out.join('\n\n') + '\n';
}

/** Per trasformarla in task: testo senza le immagini incorporate. */
export const textOnlyMarkdown = (parts: Part[]) =>
	parts
		.map((p) => (p.t === 'md' ? p.md.replace(IMAGE, '').trim() : ''))
		.filter(Boolean)
		.join('\n\n');

/** Il testo incollato sembra Markdown? Allora si formatta invece di inserirlo com'è. */
export const looksLikeMarkdown = (s: string) => /^\s*(#{1,6} |[-*+] |\d+\. |> |```|\|.+\|)/m.test(s) || /\*\*[^*\n]+\*\*|\[[^\]\n]+\]\([^)\s]+\)|`[^`\n]+`/.test(s);
