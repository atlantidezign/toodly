// Cosa finisce in un backup e cosa tocca il ripristino, con il backend simulato.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import en from '../src/lib/en.json';
import settingsSrc from '../src/lib/components/BackupDialog.svelte?raw';
import importSrc from '../src/lib/components/ImportDialog.svelte?raw';
import dataSrc from '../src/lib/components/DataDialog.svelte?raw';
import transferSrc from '../src/lib/components/VaultTransfer.svelte?raw';
import allSettingsSrc from '../src/lib/components/SettingsDialog.svelte?raw';
import backupSrc from '../src/lib/backup.ts?raw';
import { formatVersionFor, parseBackupOff, backupFileName, BACKUP_PARTS } from '../src/lib/backupparts';

const calls: { cmd: string; args: any }[] = [];
let vaultExists = true;
let memos: unknown[] = [{ id: 'n1' }];
const local = new Map<string, string>();
vi.mock('@tauri-apps/api/core', () => ({
	invoke: async (cmd: string, args: any) => {
		calls.push({ cmd, args });
		if (cmd === 'list_datasets') return [{ id: 'ds-1', name: 'Uno' }];
		if (cmd === 'list_windows') return [{ label: 'w', ws: 'ds-1' }];
		if (cmd === 'memos_dump') return memos;
		if (cmd === 'vault_status') return { exists: vaultExists, unlocked: false };
		if (cmd === 'export_zip') return 0;
		if (cmd === 'folder_exists') return args.path === '/c-e';
	}
}));
let autostart = false;
vi.mock('@tauri-apps/plugin-autostart', () => ({ isEnabled: async () => autostart, enable: async () => void (autostart = true), disable: async () => void (autostart = false) }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({}) }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ save: async () => '/tmp/x.zip', open: async () => null }));
vi.mock('../src/lib/db', () => ({ openWorkspaceDb: async () => ({ select: async () => [], execute: async () => ({ rowsAffected: 0 }) }), closeWorkspaceDb: async () => {} }));

beforeEach(() => {
	calls.length = 0;
	vaultExists = true;
	memos = [{ id: 'n1' }];
	local.clear();
	local.set('toodly.lang', 'it');
	vi.stubGlobal('localStorage', {
		get length() { return local.size; },
		key: (i: number) => [...local.keys()][i] ?? null,
		getItem: (k: string) => local.get(k) ?? null,
		setItem: (k: string, v: string) => void local.set(k, v)
	});
});
const names = () => calls.map((c) => c.cmd);
const zip = () => {
	const a = calls.find((c) => c.cmd === 'export_zip')!.args;
	return { ...a, manifest: JSON.parse(a.manifest) };
};
const plan = (o: object) => ({ path: 'x', manifest: { windows: [], prefs: {} }, workspaces: [], memos: [], vault: false, counts: {}, ...o }) as any;

describe('parti del backup', () => {
	it('il formato è il più basso che non fa perdere nulla', () => {
		expect(formatVersionFor(['todo', 'app'])).toBe(1);
		expect(formatVersionFor(['todo', 'notes', 'app'])).toBe(2);
		expect(formatVersionFor([...BACKUP_PARTS])).toBe(3);
		for (const p of ['vault', 'notes', 'app'] as const) expect(formatVersionFor([p])).toBe(3);
	});
	it('selezione: tutto di base, valori rovinati ignorati', () => {
		expect(parseBackupOff(null)).toEqual([]);
		expect(parseBackupOff('{no')).toEqual([]);
		expect(parseBackupOff('"notes"')).toEqual([]);
		expect(parseBackupOff('["notes","boh"]')).toEqual(['notes']);
	});
	it('nome del file', () => {
		expect(backupFileName(['vault'], 'S')).toBe('toodly-backup-password-S.zip');
		expect(backupFileName(['todo', 'notes'], 'S')).toBe('toodly-backup-S.zip');
	});
});

describe('esportazione', () => {
	it('«Esporta tutto» resta com\'era: senza vault', async () => {
		await (await import('../src/lib/backup')).exportAll();
		const z = zip();
		expect(z.vault).toBe(false);
		expect(z.manifest.formatVersion).toBe(2);
		expect(z.manifest.workspaces).toEqual(['ds-1']);
		expect(z.manifest.prefs).toEqual({ 'toodly.lang': 'it' });
	});
	it('una sola parte non porta con sé le altre', async () => {
		const { exportParts } = await import('../src/lib/backup');
		await exportParts(['vault']);
		let z = zip();
		expect([z.vault, z.memos, z.workspaces, z.manifest.windows, z.manifest.prefs]).toEqual([true, null, [], [], {}]);
		calls.length = 0;
		await exportParts(['todo']);
		z = zip();
		expect([z.vault, z.memos, z.workspaces.length, z.manifest.windows, z.manifest.prefs]).toEqual([false, null, 1, [], {}]);
	});
	it('senza vault si salva il resto; se non resta nulla è un errore e non si scrive', async () => {
		const { exportParts } = await import('../src/lib/backup');
		vaultExists = false;
		expect((await exportParts([...BACKUP_PARTS]))!.parts).toEqual(['todo', 'notes', 'app']);
		expect(zip().vault).toBe(false);
		calls.length = 0;
		memos = [];
		await expect(exportParts(['vault', 'notes'])).rejects.toThrow('NOTHING_TO_SAVE');
		expect(names()).not.toContain('export_zip');
	});
});

describe('ripristino', () => {
	it('sovrascrivere con sole note non tocca set, finestre e preferenze', async () => {
		await (await import('../src/lib/backup')).importReplace(plan({ memos: [{ id: 'n1' }] }));
		expect(names()).toEqual(['memos_load']);
	});
	it('soli dati dell\'app: riapre le finestre dei set che ci sono, senza eliminarne', async () => {
		await (await import('../src/lib/backup')).importReplace(plan({ manifest: { windows: [{ ws: 'ds-1' }, { ws: 'ds-1' }, { ws: 'sparito' }], prefs: { 'toodly.lang': 'en', altro: 'x' } } }));
		const r = calls.find((c) => c.cmd === 'replace_layout')!.args;
		expect(r.windows.map((w: any) => w.ws)).toEqual(['ds-1']);
		expect(r.removeDatasets).toEqual([]);
		expect(local.get('toodly.lang')).toBe('en');
		expect(local.has('altro')).toBe(false);
	});
});

describe('impostazioni del backup automatico', () => {
	const K = (k: string) => local.get('toodly-internal.autoBackup' + k);
	const settings = (o: object) => plan({ memos: [{ id: 'n1' }], manifest: { windows: [], prefs: {}, autoBackup: o } });
	it('vanno nello zip con i dati dell\'app, e solo con quelli', async () => {
		const { exportParts } = await import('../src/lib/backup');
		local.set('toodly-internal.autoBackup', 'weekly');
		local.set('toodly-internal.autoBackupDir', '/b');
		local.set('toodly-internal.autoBackupKeep', '14');
		await exportParts(['app']);
		expect(zip().manifest.autoBackup).toEqual({ mode: 'weekly', dir: '/b', keep: 14 });
		calls.length = 0;
		await exportParts(['todo']);
		expect(zip().manifest.autoBackup).toBeUndefined();
	});
	it('si ripristinano; una cartella che non c\'è lascia quella attuale e viene segnalata', async () => {
		const { importReplace } = await import('../src/lib/backup');
		vi.stubGlobal('location', { reload() {} });
		local.set('toodly-internal.autoBackupDir', '/qui');
		await importReplace(settings({ mode: 'daily', dir: '/non-c-e', keep: 30 }));
		expect([K(''), K('Dir'), K('Keep'), K('MissingDir')]).toEqual(['daily', '/qui', '30', '/non-c-e']);
		await importReplace(settings({ mode: 'weekly', dir: '/c-e', keep: 99 }));
		expect([K(''), K('Dir'), K('Keep'), K('MissingDir')]).toEqual(['weekly', '/c-e', '30', '']);
	});
});

describe('altre impostazioni dell\'app', () => {
	it('avvio con il sistema: nello zip con i dati dell\'app e ripristinato', async () => {
		const { exportParts, importReplace } = await import('../src/lib/backup');
		autostart = true;
		await exportParts(['app']);
		expect(zip().manifest.autostart).toBe(true);
		vi.stubGlobal('location', { reload() {} });
		autostart = false;
		await importReplace(plan({ manifest: { windows: [], prefs: {}, autostart: true } }));
		expect(autostart).toBe(true);
		await importReplace(plan({ manifest: { windows: [], prefs: {}, autostart: false } }));
		expect(autostart).toBe(false);
	});
	it('riscrive le copie su file, che all\'avvio prevalgono', async () => {
		const { importReplace } = await import('../src/lib/backup');
		vi.stubGlobal('location', { reload() {} });
		await importReplace(plan({ manifest: { windows: [], prefs: { 'toodly.syncEvery': '15', 'toodly.showVault': '1', 'toodly.vaultClosed': '["g"]' } } }));
		const file = (key: string) => calls.find((c) => c.cmd === 'set_local_pref' && c.args.key === key)?.args.value;
		expect(file('sync-every')).toBe('15');
		expect(JSON.parse(file('vault-view')).closed).toEqual(['g']);
		expect(calls.find((c) => c.cmd === 'set_vault_visible')!.args).toEqual({ visible: true });
	});
});

describe('backup automatico', () => {
	it('segue la selezione e senza selezione non parte', async () => {
		const ui = await import('../src/lib/uiprefs.svelte');
		const { runAutoBackup } = await import('../src/lib/autobackup.svelte');
		local.set('toodly-internal.autoBackupDir', '/b');
		ui.setBackupPart('todo', false);
		ui.setBackupPart('app', false);
		expect(JSON.parse(local.get('toodly.backupOff')!)).toEqual(['todo', 'app']);
		expect(await runAutoBackup(true)).toBe(true);
		expect(zip().manifest.parts).toEqual(['vault', 'notes']);
		expect(zip().dest).toMatch(/^\/b\/toodly-auto-.*\.zip$/);
		calls.length = 0;
		ui.setBackupPart('vault', false);
		ui.setBackupPart('notes', false);
		expect(await runAutoBackup(true)).toBe(false);
		expect(names()).not.toContain('export_zip');
	});
});

it('ogni testo delle finestre di backup ha la traduzione inglese', () => {
	for (const src of [settingsSrc, importSrc, dataSrc, transferSrc, backupSrc, allSettingsSrc])
		for (const m of src.matchAll(/\btt?\('((?:[^'\\]|\\.)*)'/g)) expect(en).toHaveProperty([m[1].replace(/\\'/g, "'")]);
});
