import { describe, it, expect, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
import { strength, daysToExpiry, safeUrl, vaultErrorKey } from '../src/lib/vault';

describe('vault helpers', () => {
	it('strength grows with length and variety', () => {
		expect(strength('')).toBe(0);
		expect(strength('abc')).toBe(1);
		expect(strength('correct horse battery staple')).toBeGreaterThanOrEqual(3);
		expect(strength('Xk9$vQ2!mZp7#Lr4wT8&')).toBe(4);
		expect(strength('Xk9$vQ2!mZp7#Lr4wT8&')).toBeGreaterThan(strength('abcdefgh'));
	});

	it('daysToExpiry', () => {
		expect(daysToExpiry(null)).toBeNull();
		expect(daysToExpiry('boh')).toBeNull();
		expect(daysToExpiry('2000-01-01')!).toBeLessThan(0);
		const far = new Date(Date.now() + 40 * 86400000).toISOString().slice(0, 10);
		expect(daysToExpiry(far)!).toBeGreaterThan(30);
	});

	it('safeUrl only allows http(s)', () => {
		expect(safeUrl('example.com')).toBe('https://example.com/');
		expect(safeUrl('http://a.b/x')).toBe('http://a.b/x');
		expect(safeUrl('javascript:alert(1)')).toBeNull();
		expect(safeUrl('file:///etc/passwd')).toBeNull();
		expect(safeUrl('  ')).toBeNull();
	});

	it('maps backend error codes', () => {
		expect(vaultErrorKey('WRONG_PASSWORD').key).toBe('Password errata');
		expect(vaultErrorKey('WEAK_PASSWORD:12')).toMatchObject({ n: 12 });
		expect(vaultErrorKey('INVALID:title is required')).toMatchObject({ msg: 'title is required' });
		expect(vaultErrorKey('qualcosa').key).toBe('Operazione non riuscita');
	});
});
