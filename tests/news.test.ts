import { describe, expect, it } from 'vitest';
import { badgeText, newsKey, summary, trayText, type NewsKey } from '../src/lib/newslogic';
import en from '../src/lib/en.json';

const t = (k: string, p?: Record<string, number>) => k.replace(/\{(\w+)\}/g, (_, x) => String(p?.[x] ?? ''));
const task = (id: string, store = 'main'): NewsKey => ({ kind: 'task', store, id });

describe('novità dalla sincronizzazione', () => {
	it('conta gli elementi diversi, divisi per tipo', () => {
		expect(summary([], t)).toBe('');
		expect(summary([task('a')], t)).toBe('1 todo');
		// lo stesso task arrivato due volte vale uno; lo stesso id in un altro set è un altro task
		expect(summary([task('a'), task('a'), task('a', 'casa'), { kind: 'vault', store: '', id: 'v' }], t)).toBe('2 todo, 1 password');
	});
	it('ignora i tipi che questa versione non conosce', () => {
		expect(summary([{ kind: 'note' as never, store: 'main', id: 'n' }], t)).toBe('');
	});
	it('la chiave distingue tipo e set', () => {
		expect(new Set([task('a'), task('a', 'x'), { kind: 'vault', store: '', id: 'a' } as NewsKey].map(newsKey)).size).toBe(3);
	});
	it('nella barra le novità hanno il «+» e precedono scaduti e di oggi', () => {
		expect(badgeText(0, 0)).toBe('');
		expect(badgeText(0, 7)).toBe('7');
		expect(badgeText(0, 120)).toBe('99+');
		expect(badgeText(3, 7)).toBe('+3');
		expect(badgeText(12, 7)).toBe('9+');
	});
	it('nel tray sta una cifra', () => {
		expect([0, 4, 10].map(trayText)).toEqual(['', '4', '9+']);
	});
	it('i testi hanno la traduzione inglese', () => {
		for (const k of ['1 todo', '{n} todo', '1 password', '{n} password', 'Novità dalla sincronizzazione', 'Arrivati con la sincronizzazione: {what}']) expect(en).toHaveProperty([k]);
	});
});
