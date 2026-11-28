// Le impostazioni si salvano e si ricaricano: simula un riavvio rileggendo i moduli con lo stesso localStorage.
import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: async () => undefined }));

class MemStorage {
	m = new Map<string, string>();
	getItem(k: string) { return this.m.has(k) ? this.m.get(k)! : null; }
	setItem(k: string, v: string) { this.m.set(k, String(v)); }
	removeItem(k: string) { this.m.delete(k); }
	clear() { this.m.clear(); }
}
const store = new MemStorage();
const doc = { documentElement: { dataset: {} as Record<string, string>, style: { setProperty() {}, removeProperty() {} }, classList: { toggle() {}, add() {}, remove() {} }, setAttribute() {}, removeAttribute() {}, getAttribute: () => null } };

beforeEach(() => {
	store.clear();
	vi.resetModules();
	vi.stubGlobal('localStorage', store);
	vi.stubGlobal('document', doc);
	vi.stubGlobal('window', { addEventListener() {}, matchMedia: () => ({ matches: false, addEventListener() {} }) });
	vi.stubGlobal('navigator', { userAgent: 'test' });
	vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {} }));
});

async function restart() {
	vi.resetModules();
	const m = await import('../src/lib/uiprefs.svelte');
	m.initUiPrefs();
	return m;
}

describe('impostazioni di interfaccia', () => {
	it('i valori predefiniti sono quelli attesi (vault spento)', async () => {
		const { uiprefs } = await restart();
		expect(uiprefs.showVault).toBe(false);
		expect(uiprefs.vaultIdle).toBe(300);
		expect(uiprefs.vaultClip).toBe(30);
		expect(uiprefs.showBadge).toBe(true);
		expect(uiprefs.remindersEnabled).toBe(true);
	});

	it('ogni impostazione sopravvive al riavvio', async () => {
		const m = await restart();
		m.setShowVault(true);
		m.setVaultIdle(900);
		m.setVaultClip(60);
		m.setShowBadge(false);
		m.setShowNumbers(true);
		m.setShowEconomy(true);
		m.setEconomyIn('budget', false);
		m.setRemindersEnabled(false);
		m.setAllDayTime('07:30');
		m.setPromptDone(true);
		m.setTourDone(false);
		m.setDensity('compact');
		m.setTextScale(125);
		m.toggleSection('lists');
		const u = (await restart()).uiprefs;
		expect(u.showVault).toBe(true);
		expect(u.vaultIdle).toBe(900);
		expect(u.vaultClip).toBe(60);
		expect(u.showBadge).toBe(false);
		expect(u.showNumbers).toBe(true);
		expect(u.showEconomy).toBe(true);
		expect(u.economyOff).toEqual(['budget']);
		expect(u.remindersEnabled).toBe(false);
		expect(u.allDayTime).toBe('07:30');
		expect(u.promptDone).toBe(true);
		expect(u.tourDone).toBe(false);
		expect(u.density).toBe('compact');
		expect(u.textScale).toBe(125);
		expect(u.closedSections).toEqual(['lists']);
	});

	it('«vault attivo» sì → no → sì viene ricordato ogni volta', async () => {
		const m = await restart();
		m.setShowVault(true);
		expect((await restart()).uiprefs.showVault).toBe(true);
		(await restart()).setShowVault(false);
		expect((await restart()).uiprefs.showVault).toBe(false);
		(await restart()).setShowVault(true);
		expect((await restart()).uiprefs.showVault).toBe(true);
	});

	it('il blocco del vault «mai» (0) si conserva e valori rovinati tornano ai predefiniti', async () => {
		const m = await restart();
		m.setVaultIdle(0);
		m.setVaultClip(0);
		let u = (await restart()).uiprefs;
		expect([u.vaultIdle, u.vaultClip]).toEqual([0, 0]);
		store.setItem('toodly.vaultIdle', 'boh');
		store.setItem('toodly.vaultClip', '-5');
		store.setItem('toodly.allDayTime', '9');
		store.setItem('toodly.density', 'xxl');
		store.setItem('toodly.textScale', '77');
		store.setItem('toodly.economyOff', '{non json');
		u = (await restart()).uiprefs;
		expect([u.vaultIdle, u.vaultClip, u.allDayTime, u.density, u.textScale, u.economyOff]).toEqual([300, 30, '09:00', 'normal', 100, []]);
	});
});

describe('tema e lingua', () => {
	it('tema, stile e lingua sopravvivono al riavvio', async () => {
		let th = await import('../src/lib/theme.svelte');
		th.setTheme('dark');
		th.setThemeStyle('crt');
		let i18n = await import('../src/lib/i18n.svelte');
		i18n.setLang('en');
		vi.resetModules();
		th = await import('../src/lib/theme.svelte');
		th.initTheme();
		expect(th.theme.value).toBe('dark');
		expect(th.theme.style).toBe('crt');
		i18n = await import('../src/lib/i18n.svelte');
		i18n.initLang?.();
		expect(i18n.i18n.lang).toBe('en');
	});
});
