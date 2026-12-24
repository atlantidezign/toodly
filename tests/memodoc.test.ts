import { describe, it, expect } from 'vitest';
import { parseBody, serializeBody, plainText, makePreview, firstImage, sortNotes, matchesQuery, snippet, strokeHit, toMarkdown, textOnlyMarkdown, looksLikeMarkdown, isEmptyNote, type Part, type Stroke } from '../src/lib/memodoc';

const stroke: Stroke = { c: 'ink', w: 3, p: [0, 0, 0.5, 100, 0, 0.5] };
const draw = (s: Stroke[] = [stroke]): Part => ({ t: 'draw', id: 'd', w: 600, h: 200, s });
const md = (s: string): Part => ({ t: 'md', id: 'm', md: s });

describe('note: corpo', () => {
	it('una nota vuota non scrive nulla', () => {
		expect(serializeBody(parseBody(''))).toBe('');
		expect(isEmptyNote('  ', [md('  \n'), draw([])])).toBe(true);
		expect(isEmptyNote('t', [])).toBe(false);
	});
	it('rileggere e risalvare non cambia il corpo (la data resta)', () => {
		const body = serializeBody([md('# Titolo\n\n- uno'), draw(), md('fine')]);
		expect(serializeBody(parseBody(body))).toBe(body);
	});
	it('unisce i testi vicini e tiene come testo ciò che non capisce', () => {
		expect(serializeBody([md('a'), draw([]), md('b')])).toBe('{"blocks":[{"t":"md","md":"a\\n\\nb"}]}');
		expect((parseBody('ciao')[0] as { md: string }).md).toBe('ciao');
	});
});

describe('note: testo e miniatura', () => {
	it('toglie i segni del Markdown', () => {
		expect(plainText('## Spesa\n\n- [ ] **pane**\n- [x] [latte](http://a)\n\n> `ok`')).toBe('Spesa pane latte ok');
		expect(plainText('![foto](data:image/png;base64,AAAA) dopo')).toBe('foto dopo');
	});
	it('la miniatura non contiene immagini intere né tutti i punti', () => {
		const long: Stroke = { c: 'ink', w: 3, p: Array.from({ length: 3000 * 3 }, (_, i) => i % 100) };
		const parts = [md('testo ![x](data:image/png;base64,' + 'A'.repeat(5000) + ')'), draw([long])];
		const p = makePreview(parts);
		expect(p.md).toBe('testo');
		expect(p.d!.s[0].p.length / 3).toBeLessThanOrEqual(601);
		expect(firstImage(parts)).toMatch(/^data:image\/png/);
	});
	it('esporta in Markdown', () => {
		expect(toMarkdown('T', [md('a'), draw()], () => 'data:image/png;base64,x')).toBe('# T\n\na\n\n![](data:image/png;base64,x)\n');
		expect(textOnlyMarkdown([md('a ![](data:image/png;base64,x)'), draw()])).toBe('a');
	});
	it('riconosce il Markdown incollato', () => {
		expect(looksLikeMarkdown('- uno\n- due')).toBe(true);
		expect(looksLikeMarkdown('una **parola**')).toBe(true);
		expect(looksLikeMarkdown('solo una frase - con un trattino')).toBe(false);
	});
});

describe('note: elenco', () => {
	const list = [
		{ title: 'beta', modified_at: '2026-01-02' },
		{ title: 'Alfa 10', modified_at: '2026-01-01' },
		{ title: 'alfa 2', modified_at: '2026-01-03' }
	];
	const t = (n: (typeof list)[number]) => n.title;
	it('ordina per data e per titolo', () => {
		expect(sortNotes(list, 'd-', t, 'it').map(t)).toEqual(['alfa 2', 'beta', 'Alfa 10']);
		expect(sortNotes(list, 't+', t, 'it').map(t)).toEqual(['alfa 2', 'Alfa 10', 'beta']);
		expect(sortNotes(list, 't-', t, 'it')[0].title).toBe('beta');
	});
	it('cerca senza accenti e mostra il punto trovato', () => {
		expect(matchesQuery('Città', 'il caffè', 'citta caffe')).toBe(true);
		expect(matchesQuery('Città', '', 'mare')).toBe(false);
		expect(snippet('x '.repeat(60) + 'ago nel pagliaio', 'ago')).toContain('ago nel');
	});
	it('la gomma prende il tratto anche tra due punti', () => {
		expect(strokeHit(stroke, 50, 5, 9)).toBe(true);
		expect(strokeHit(stroke, 50, 30, 9)).toBe(false);
	});
});
