/** Ponte verso l'archivio delle note (src-tauri/src/memos). */
import { invoke } from '@tauri-apps/api/core';

export interface MemoHead {
	id: string;
	title: string;
	text: string;
	preview: string;
	icon: string;
	color: string;
	pinned: boolean;
	created_at: string;
	modified_at: string;
	/** vuoto se non è nel cestino */
	deleted_at: string;
	conflict: boolean;
}
export interface Memo {
	id: string;
	title: string;
	body: string;
	text: string;
	preview: string;
	icon: string;
	color: string;
	pinned: boolean;
	created_at: string;
	modified_at: string;
	deleted_at: string;
	ver: string;
}
export interface MemoFull extends Memo {
	conflict: { memo: Memo; device: string } | null;
}
export type MemoDraft = Pick<Memo, 'id' | 'title' | 'body' | 'text' | 'preview' | 'icon' | 'color' | 'pinned'> & {
	/** versione da cui si è partiti: se nel frattempo ne è arrivata un'altra diventa un conflitto */
	base: string;
};
export interface MemoSaved {
	ver: string;
	changed: boolean;
	conflict: boolean;
}

export const memoApi = {
	list: (trash = false) => invoke<MemoHead[]>('memos_list', { trash }),
	get: (id: string) => invoke<MemoFull | null>('memo_get', { id }),
	save: (draft: MemoDraft) => invoke<MemoSaved>('memo_save', { draft }),
	trash: (id: string) => invoke<boolean>('memo_trash', { id }),
	restore: (id: string) => invoke<boolean>('memo_restore', { id }),
	purge: (id: string) => invoke<boolean>('memo_purge', { id }),
	resolve: (id: string, keepTheirs: boolean) => invoke<boolean>('memo_resolve', { id, keepTheirs }),
	editing: (open: boolean) => invoke<void>('memo_editing', { open }),
	wipe: () => invoke<void>('memos_wipe'),
	dump: () => invoke<Record<string, unknown>[]>('memos_dump'),
	load: (memos: Record<string, unknown>[], replace: boolean) => invoke<number>('memos_load', { memos, replace })
};
