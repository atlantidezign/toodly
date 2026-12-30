/** Le parti di un backup (logica pura, testata): i tre filoni dell'app e i dati dell'app stessa. */
export const BACKUP_PARTS = ['todo', 'vault', 'notes', 'app'] as const;
export type BackupPart = (typeof BACKUP_PARTS)[number];

/** Versione più recente del formato del file di esportazione (manifest.formatVersion). */
export const EXPORT_FORMAT_VERSION = 3;

/**
 * Versione del formato per ciò che il file contiene davvero: la più bassa che non fa perdere nulla.
 * 1 = set di dati; 2 = anche le Note; 3 = c'è il vault oppure mancano i set di dati (una versione
 * precedente, con «Sovrascrivi», cancellerebbe tutto senza avere nulla da ripristinare).
 */
export function formatVersionFor(parts: readonly BackupPart[]): number {
	if (parts.includes('vault') || !parts.includes('todo')) return EXPORT_FORMAT_VERSION;
	return parts.includes('notes') ? 2 : 1;
}

/** Parti escluse lette dalle preferenze: valori sconosciuti o rovinati si ignorano (tutto incluso). */
export function parseBackupOff(raw: string | null): BackupPart[] {
	try {
		const v = JSON.parse(raw ?? '[]');
		return Array.isArray(v) ? BACKUP_PARTS.filter((p) => v.includes(p)) : [];
	} catch {
		return [];
	}
}

const FILE_TAG: Record<BackupPart, string> = { todo: 'todo', vault: 'password', notes: 'note', app: 'app' };

/** Nome proposto: `toodly-backup-<data>.zip`, con la parte nel nome se è una sola. */
export const backupFileName = (parts: readonly BackupPart[], stamp: string) =>
	parts.length === 1 ? `toodly-backup-${FILE_TAG[parts[0]]}-${stamp}.zip` : `toodly-backup-${stamp}.zip`;
