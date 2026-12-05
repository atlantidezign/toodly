import { describe, it, expect } from 'vitest';
import { sortEntries, nextSort, issuesOf, ignoreMark, isIgnored, shortUrl } from '../src/lib/vaultview';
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
		const f: VaultAuditFinding = { id: 'x', weak: true, reused: [], site: false, similar: [], since: 't0' };
		const mark = ignoreMark(f);
		expect(issuesOf(f)).toEqual(['weak']);
		expect(isIgnored(f, mark)).toBe(true);
		expect(isIgnored(f, undefined)).toBe(false);
		expect(isIgnored({ ...f, since: 't1' }, mark)).toBe(false);
		expect(isIgnored({ ...f, reused: ['y'] }, mark)).toBe(false);
	});
});
