import { describe, expect, it } from 'vitest';
import { MAX_PLANNED, notificationId, planReminders, type Planned, type Reminder } from '../src/lib/remindplan';

const NOW = 1_000_000_000_000;
const H = 3600_000;
const r = (key: string, at: number, title = key): Reminder => ({ key, at, title, body: 'b' });
const plan = (wanted: Reminder[], planned: Planned = {}, seen: Record<string, number> = {}, now = NOW) => planReminders(wanted, planned, seen, now, 12 * H, 72 * H);

describe('promemoria programmati', () => {
	it('programma i futuri una volta sola', () => {
		const first = plan([r('a', NOW + H), r('b', NOW + 2 * H)]);
		expect(first.schedule.map((x) => x.key)).toEqual(['a', 'b']);
		expect(first.missed).toEqual([]);
		const again = plan([r('a', NOW + H), r('b', NOW + 2 * H)], first.planned);
		expect(again.schedule).toEqual([]);
		expect(again.cancel).toEqual([]);
	});

	it('riprogramma se cambia il testo, annulla se il task sparisce', () => {
		const first = plan([r('a', NOW + H), r('b', NOW + H)]);
		const next = plan([r('a', NOW + H, 'nuovo titolo')], first.planned);
		expect(next.schedule.map((x) => x.title)).toEqual(['nuovo titolo']);
		expect(next.schedule[0].id).toBe(first.planned.a.id);
		expect(next.cancel).toEqual([first.planned.b.id]);
	});

	it('quello già suonato non si annulla né si ripete', () => {
		const first = plan([r('a', NOW + H)]);
		const later = plan([r('a', NOW + H)], first.planned, {}, NOW + 2 * H);
		expect(later).toMatchObject({ schedule: [], cancel: [], missed: [], delivered: ['a'] });
		// completato dopo che era suonato: la notifica resta dov'è
		expect(plan([], first.planned, {}, NOW + 2 * H).cancel).toEqual([]);
		expect(plan([], first.planned, {}, NOW + 100 * H).planned).toEqual({});
	});

	it('uno passato e mai programmato si mostra subito, se non troppo vecchio e non già visto', () => {
		expect(plan([r('a', NOW - H)]).missed.map((x) => x.key)).toEqual(['a']);
		expect(plan([r('a', NOW - 13 * H)]).missed).toEqual([]);
		expect(plan([r('a', NOW - H)], {}, { a: NOW }).missed).toEqual([]);
	});

	it('non supera il limite degli allarmi e tiene i più vicini', () => {
		const many = Array.from({ length: MAX_PLANNED + 5 }, (_, i) => r(`k${i}`, NOW + (MAX_PLANNED + 5 - i) * H));
		const p = plan(many);
		expect(p.schedule).toHaveLength(MAX_PLANNED);
		expect(p.schedule[0].key).toBe(`k${MAX_PLANNED + 4}`);
	});

	it('gli id sono interi positivi a 31 bit', () => {
		for (const k of ['', 'a', 'set|task|2026-01-01||10']) {
			const id = notificationId(k);
			expect(Number.isInteger(id) && id > 0 && id < 2 ** 31).toBe(true);
		}
	});
});
