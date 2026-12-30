import { describe, it, expect } from 'vitest';
import { sortEntries, nextSort, issuesOf, ignoreMark, isIgnored, shortUrl, parseView, oldBefore } from '../src/lib/vaultview';
import type { VaultAuditFinding, VaultHeader } from '../src/lib/vault';

const h = (title: string, username: string, updated_at: string): VaultHeader => ({ id: title, kind: 'entry', title, username, url: '', parent_id: null, icon: null, expires_at: null, favorite: false, has_totp: false, created_at: updated_at, updated_at });
const list = [h('b', '', '2026-02-01'), h('a', 'zed', '2026-01-01'), h('c', 'amy', '2026-03-01')];
const titles = (key: 'title' | 'username' | 'updated', dir: 1 | -1) => sortEntries(list, { key, dir }, () => '').map((e) => e.title).join('');

describe('vault list', () => {
	it('sorts by column, empty values last in both directions', () => {
		expect(titles('title', 1)).toBe('abc');
		expect(titles('title', -1)).toBe('cba');
		expect(titles('username', 1)).toBe('cab');
		expect(titles('username', -1)).toBe('acb');
		expect(titles('updated', -1)).toBe('cba');
		expect(list[0].title).toBe('b'); // l'originale non si tocca
	});
	it('toggles the direction and starts dates from the newest', () => {
		expect(nextSort({ key: 'title', dir: 1 }, 'title')).toEqual({ key: 'title', dir: -1 });
		expect(nextSort({ key: 'title', dir: -1 }, 'updated')).toEqual({ key: 'updated', dir: -1 });
	});
	it('shortens addresses', () => expect(shortUrl('https://www.example.com/')).toBe('example.com'));
	it('keeps a warning ignored until the password changes or a new kind of problem appears', () => {
		const f: VaultAuditFinding = { id: 'x', weak: true, reused: [], site: false, similar: [], old: false, since: 't0' };
		const mark = ignoreMark(f);
		expect(issuesOf(f)).toEqual(['weak']);
		expect(isIgnored(f, mark)).toBe(true);
		expect(isIgnored(f, undefined)).toBe(false);
		expect(isIgnored({ ...f, since: 't1' }, mark)).toBe(false);
		expect(isIgnored({ ...f, reused: ['y'] }, mark)).toBe(false);
		expect(issuesOf({ ...f, old: true })).toEqual(['weak', 'old']);
		expect(isIgnored({ ...f, old: true }, mark)).toBe(false);
	});
});

describe('old passwords', () => {
	it('computes the day before which a password counts as old', () => {
		expect(oldBefore(24, new Date(2026, 11, 30))).toBe('2024-12-30');
		expect(oldBefore(12, new Date(2026, 0, 15))).toBe('2025-01-15');
		expect(oldBefore(0, new Date())).toBeNull();
	});
});

describe('saved view', () => {
	it('reads back what was closed and how it was sorted', () => {
		const text = JSON.stringify({ closed: [':favorites', 'g1'], sort: { key: 'url', dir: -1 }, ignored: { a: 'x|weak' }, oldAfter: 12 });
		expect(parseView(text)).toEqual({ closed: [':favorites', 'g1'], sort: { key: 'url', dir: -1 }, ignored: { a: 'x|weak' }, oldAfter: 12 });
	});
	it('drops what is not valid and refuses unreadable files', () => {
		expect(parseView('{"closed":[1,"a"],"sort":{"key":"boh","dir":1},"ignored":[]}')).toEqual({ closed: ['a'], sort: { key: 'title', dir: 1 }, ignored: {}, oldAfter: 24 });
		expect(parseView(null)).toBeNull();
		expect(parseView('{tronc')).toBeNull();
		expect(parseView('[1]')).toBeNull();
	});
});
