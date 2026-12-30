/** Ponte verso il vault delle password (tutta la crittografia e le chiavi stanno in Rust: qui passano solo comandi e dati già decifrati a richiesta). */
import { invoke } from '@tauri-apps/api/core';

export interface VaultStatus {
	exists: boolean;
	unlocked: boolean;
	min_password_len: number;
	idle_secs: number;
	clipboard_secs: number;
}
export interface VaultIcon {
	name: string;
	color: string;
}
export interface VaultTotp {
	secret_b32: string;
	algo: string;
	digits: number;
	period: number;
	issuer: string;
}
export interface VaultHistoryItem {
	password: string;
	changed_at: string;
}
/** Elemento per elenchi e ricerca: nessun segreto. */
export interface VaultHeader {
	id: string;
	kind: 'entry' | 'group';
	title: string;
	username: string;
	url: string;
	parent_id: string | null;
	icon: VaultIcon | null;
	expires_at: string | null;
	favorite: boolean;
	has_totp: boolean;
	created_at: string;
	updated_at: string;
}
export interface EntryPayload {
	kind: 'entry';
	group_id: string | null;
	title: string;
	username: string;
	password: string;
	url: string;
	notes: string;
	totp: VaultTotp | null;
	icon: VaultIcon | null;
	expires_at: string | null;
	favorite: boolean;
	history: VaultHistoryItem[];
}
export interface GroupPayload {
	kind: 'group';
	name: string;
	parent_id: string | null;
	icon: VaultIcon | null;
}
export type VaultPayload = EntryPayload | GroupPayload;
export type VaultItem = (EntryPayload | GroupPayload) & { id: string; created_at: string; updated_at: string };
export interface GenOptions {
	length: number;
	lower: boolean;
	upper: boolean;
	digits: boolean;
	symbols: boolean;
	exclude_ambiguous: boolean;
}
/** Segnalazione sulle password di una voce (calcolata in Rust: nessun segreto). */
export interface VaultAuditFinding {
	id: string;
	weak: boolean;
	reused: string[];
	site: boolean;
	similar: string[];
	/** non cambiata da prima della data chiesta al controllo */
	old: boolean;
	since: string;
}

export type CopyField = 'password' | 'username' | 'url' | 'notes' | 'totp';

export interface ImportReport {
	imported: number;
	duplicates: number;
	empty: number;
	groups_created: number;
	totp_ignored: number;
}

export interface PhraseOptions {
	words: number;
	lang: 'it' | 'en';
	separator: string;
	capitalize: boolean;
	number: boolean;
}

export const vaultApi = {
	status: () => invoke<VaultStatus>('vault_status'),
	configure: (idleSecs: number, clipboardSecs: number) => invoke<void>('vault_configure', { idleSecs, clipboardSecs }),
	touch: () => invoke<void>('vault_touch'),
	create: (password: string, withRecovery: boolean, allowWeak = false) => invoke<{ recovery: string | null }>('vault_create', { password, withRecovery, allowWeak }),
	unlock: (password: string) => invoke<void>('vault_unlock', { password }),
	unlockRecovery: (key: string) => invoke<void>('vault_unlock_recovery', { key }),
	lock: () => invoke<void>('vault_lock'),
	/** Scarta il vault di questo dispositivo (si usa quello dell'altro): vedi la sincronizzazione. */
	discard: () => invoke<void>('vault_discard'),
	changePassword: (old: string, nw: string, allowWeak = false) => invoke<void>('vault_change_password', { old, new: nw, allowWeak }),
	setRecovery: () => invoke<string>('vault_set_recovery'),
	list: () => invoke<VaultHeader[]>('vault_list'),
	get: (id: string) => invoke<VaultItem>('vault_get', { id }),
	/** `oldBefore` (AAAA-MM-GG): segnala le password in uso da prima; null = non si controlla */
	audit: (oldBefore: string | null) => invoke<VaultAuditFinding[]>('vault_audit', { oldBefore }),
	save: (id: string | null, payload: VaultPayload) => invoke<VaultItem>('vault_save', { id, payload }),
	remove: (id: string) => invoke<void>('vault_delete', { id }),
	totp: (id: string) => invoke<{ code: string; seconds_left: number }>('vault_totp', { id }),
	copy: (id: string, field: CopyField) => invoke<void>('vault_copy', { id, field }),
	generate: (options?: Partial<GenOptions>) => invoke<string>('vault_generate', { options: options ?? null }),
	passphrase: (options?: Partial<PhraseOptions>) => invoke<string>('vault_passphrase', { options: options ?? null }),
	parseOtpauth: (uri: string) => invoke<VaultTotp>('vault_parse_otpauth', { uri }),
	openUrl: (id: string) => invoke<void>('vault_open_url', { id }),
	exportCsv: (path: string, password: string) => invoke<number>('vault_export_csv', { path, password }),
	importCsv: (path: string) => invoke<ImportReport>('vault_import_csv', { path }),
	backup: (path: string) => invoke<void>('vault_backup', { path }),
	restore: (path: string, replace: boolean) => invoke<void>('vault_restore', { path, replace }),
	/** Ripristina il vault contenuto in uno zip di backup. */
	restoreFromBackup: (path: string, replace: boolean) => invoke<void>('restore_backup_vault', { path, replace }),
	/** Versioni sostituite da una modifica concorrente arrivata con la sincronizzazione (ultimi 30 giorni). */
	overwrittenList: () => invoke<VaultOverwritten[]>('vault_overwritten_list'),
	overwrittenRestore: (seq: number) => invoke<VaultItem>('vault_overwritten_restore', { seq }),
	overwrittenDiscard: (seq: number) => invoke<void>('vault_overwritten_discard', { seq })
};

export interface VaultOverwritten {
	seq: number;
	archived_at: string;
	header: VaultHeader;
}

/** Codici di errore del backend → testo (chiavi i18n) e parametri. */
export function vaultErrorKey(e: unknown): { key: string; n?: number; msg?: string } {
	const s = String(e ?? '');
	if (s === 'WRONG_PASSWORD') return { key: 'Password errata' };
	if (s === 'VAULT_LOCKED') return { key: 'Il vault è bloccato' };
	if (s === 'NOT_FOUND') return { key: 'Elemento non trovato' };
	if (s === 'ALREADY_EXISTS') return { key: 'Esiste già un vault' };
	if (s.startsWith('WEAK_PASSWORD:')) return { key: 'La password master deve avere almeno {n} caratteri', n: Number(s.slice(14)) || 12 };
	if (s === 'COMMON_PASSWORD') return { key: 'Questa password è tra le più comuni' };
	if (s.startsWith('INVALID:')) return { key: 'Dati non validi', msg: s.slice(8) };
	return { key: 'Operazione non riuscita', msg: s };
}

/** Stima grossolana della robustezza (0–4) per l'indicatore: lunghezza e varietà di caratteri. */
export function strength(pw: string): number {
	if (!pw) return 0;
	let classes = 0;
	if (/[a-z]/.test(pw)) classes++;
	if (/[A-Z]/.test(pw)) classes++;
	if (/\d/.test(pw)) classes++;
	if (/[^A-Za-z0-9]/.test(pw)) classes++;
	const bits = pw.length * Math.log2(Math.max(2, [26, 52, 62, 94][Math.max(0, classes - 1)]));
	if (bits < 40) return 1;
	if (bits < 60) return 2;
	if (bits < 80) return 3;
	return 4;
}

/** Giorni alla scadenza (negativo se scaduta); null se non impostata. */
export function daysToExpiry(expires: string | null | undefined): number | null {
	if (!expires) return null;
	const d = new Date(expires.length <= 10 ? expires + 'T23:59:59' : expires);
	if (isNaN(d.getTime())) return null;
	return Math.floor((d.getTime() - Date.now()) / 86400000);
}

/** Apre un indirizzo solo se è http(s): niente javascript:, file: e simili. */
export function safeUrl(u: string): string | null {
	const s = u.trim();
	if (!s) return null;
	const withScheme = /^[a-z][a-z0-9+.-]*:/i.test(s) ? s : 'https://' + s;
	try {
		const p = new URL(withScheme);
		return p.protocol === 'http:' || p.protocol === 'https:' ? p.href : null;
	} catch {
		return null;
	}
}
