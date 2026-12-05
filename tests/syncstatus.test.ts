import { describe, it, expect } from 'vitest';
import { setToOpen, seenRecently, since, latestPeer, overallLink, parseEvery, autoDue } from '../src/lib/syncstatus';

const first = { id: 'd-phone', name: 'Dati principali', items: 0, lists: 1 };

describe('setToOpen', () => {
	it('opens the PC set when the phone only has its empty first set', () => {
		expect(setToOpen(first, [{ id: 'main', tasks: 12 }])).toEqual({ open: 'main', dropCurrent: true });
	});
	it('keeps the empty set when the other device has it too (already copied by an older version)', () => {
		expect(setToOpen(first, [{ id: 'd-phone', tasks: 0 }, { id: 'main', tasks: 3 }])).toEqual({ open: 'main', dropCurrent: false });
	});
	it('prefers the main set, then the fullest one', () => {
		expect(setToOpen(first, [{ id: 'd-a', tasks: 50 }, { id: 'main', tasks: 1 }])?.open).toBe('main');
		expect(setToOpen(first, [{ id: 'd-a', tasks: 5 }, { id: 'd-b', tasks: 9 }])?.open).toBe('d-b');
	});
	it('never leaves a set that has content or was named by the user', () => {
		const synced = [{ id: 'main', tasks: 4 }];
		expect(setToOpen({ ...first, items: 1 }, synced)).toBeNull();
		expect(setToOpen({ ...first, lists: 2 }, synced)).toBeNull();
		expect(setToOpen({ ...first, name: 'Lavoro' }, synced)).toBeNull();
		expect(setToOpen({ ...first, name: 'Main data (2)' }, synced)).not.toBeNull();
	});
	it('does nothing when there is nothing better to show', () => {
		expect(setToOpen(first, [])).toBeNull();
		expect(setToOpen(first, [{ id: 'main', tasks: 0 }])).toBeNull();
		expect(setToOpen({ ...first, id: 'main' }, [{ id: 'main', tasks: 7 }])).toBeNull();
	});
});

describe('seenRecently', () => {
	const now = Date.parse('2026-12-05T12:00:00.000Z');
	it('is true only for a contact in the last five minutes', () => {
		expect(seenRecently('2026-12-05T11:58:00.000Z', now)).toBe(true);
		expect(seenRecently('2026-12-05T11:50:00.000Z', now)).toBe(false);
		expect(seenRecently(null, now)).toBe(false);
		expect(seenRecently('boh', now)).toBe(false);
	});
});

describe('indicator', () => {
	const now = Date.parse('2026-12-05T12:00:00.000Z');
	it('says how long ago the last contact was', () => {
		expect(since(null, now).unit).toBe('never');
		expect(since('2026-12-05T11:59:30.000Z', now).unit).toBe('now');
		expect(since('2026-12-05T11:55:00.000Z', now)).toEqual({ unit: 'min', n: 5 });
		expect(since('2026-12-05T09:00:00.000Z', now)).toEqual({ unit: 'hour', n: 3 });
		expect(since('2026-12-02T12:00:00.000Z', now)).toEqual({ unit: 'day', n: 3 });
		expect(since('2026-12-05T12:00:05.000Z', now).unit).toBe('now');
	});
	it('picks the device seen last', () => {
		const a = { id: 'a', last_seen: null };
		const b = { id: 'b', last_seen: '2026-12-05T10:00:00Z' };
		const c = { id: 'c', last_seen: '2026-12-05T11:00:00Z' };
		expect(latestPeer([a, b, c])?.id).toBe('c');
		expect(latestPeer([a])?.id).toBe('a');
		expect(latestPeer([])).toBeNull();
	});
	it('turns the phone dot red as soon as one PC does not answer', () => {
		expect(overallLink([], {})).toBeNull();
		expect(overallLink(['a'], {})).toBeNull();
		expect(overallLink(['a'], { a: { state: 'ok' } })).toBe('ok');
		expect(overallLink(['a', 'b'], { a: { state: 'ok' }, b: { state: 'error' } })).toBe('error');
		expect(overallLink(['a', 'b'], { a: { state: 'ok' } })).toBeNull();
		expect(overallLink(['a'], { a: { state: 'ok' }, gone: { state: 'error' } })).toBe('ok');
	});
});

describe('automatic sync', () => {
	it('defaults to five minutes and accepts only the offered intervals', () => {
		expect(parseEvery(null)).toBe(5);
		expect(parseEvery('')).toBe(5);
		expect(parseEvery('7')).toBe(5);
		expect(parseEvery('0')).toBe(0);
		expect(parseEvery('30')).toBe(30);
	});
	it('runs only in the foreground, once the interval has passed since the last attempt', () => {
		const t = 1_000_000_000;
		expect(autoDue(t, t - 5 * 60_000, 5, true)).toBe(true);
		expect(autoDue(t, t - 4 * 60_000, 5, true)).toBe(false);
		expect(autoDue(t, t - 60 * 60_000, 5, false)).toBe(false);
		expect(autoDue(t, 0, 0, true)).toBe(false);
	});
});
