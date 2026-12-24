<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import { Editor, Extension, InputRule } from '@tiptap/core';
	import StarterKit from '@tiptap/starter-kit';
	import { Markdown } from '@tiptap/markdown';
	import { TaskList, TaskItem } from '@tiptap/extension-list';
	import { TableKit } from '@tiptap/extension-table';
	import Image from '@tiptap/extension-image';
	import { looksLikeMarkdown, type TextPart } from '../../memodoc';
	import { shrinkImage } from '../../images';
	import { t } from '../../i18n.svelte';
	import { showToast } from '../../nav.svelte';
	import { openExternal } from '../../windowing';

	let {
		part,
		placeholder = '',
		onchange,
		onfocus,
		onstate
	}: {
		part: TextPart;
		placeholder?: string;
		onchange: () => void;
		onfocus: (e: Editor) => void;
		/** il cursore si è spostato: la barra aggiorna i pulsanti attivi */
		onstate: () => void;
	} = $props();

	// «[ ] » dentro un elenco puntato (cioè dopo aver scritto «- ») lo trasforma in elenco con caselle
	const CheckInList = Extension.create({
		name: 'checkInList',
		priority: 200,
		addInputRules() {
			return [
				new InputRule({
					find: /^\[( |x)?\]\s$/,
					handler: ({ range, chain, state }) => {
						const from = state.selection.$from;
						if (from.node(-1)?.type.name !== 'listItem') return null;
						chain().deleteRange(range).toggleTaskList().run();
					}
				})
			];
		}
	});

	let host: HTMLDivElement;
	let editor: Editor | undefined;
	let empty = $state(untrack(() => !part.md.trim()));

	export async function addImages(files: Iterable<File>) {
		for (const f of files) {
			if (!f.type.startsWith('image/')) continue;
			try {
				const src = await shrinkImage(f);
				editor?.chain().focus().setImage({ src }).createParagraphNear().run();
			} catch (e) {
				console.error(e);
				showToast(t('Immagine non leggibile'));
			}
		}
	}
	export const focus = () => editor?.commands.focus('end');

	onMount(() => {
		editor = new Editor({
			element: host,
			extensions: [
				StarterKit.configure({ link: { openOnClick: false }, underline: false }),
				Markdown.configure({ markedOptions: { gfm: true, breaks: true } }),
				CheckInList,
				TaskList,
				TaskItem.configure({ nested: true }),
				TableKit,
				Image.configure({ allowBase64: true })
			],
			content: part.md,
			contentType: 'markdown',
			editorProps: {
				attributes: { class: 'md note-text', role: 'textbox', 'aria-multiline': 'true', 'aria-label': t('Testo della nota') },
				handlePaste: (_view, event) => {
					const data = event.clipboardData;
					const files = [...(data?.files ?? [])].filter((f) => f.type.startsWith('image/'));
					if (files.length) {
						void addImages(files);
						return true;
					}
					const text = data?.getData('text/plain') ?? '';
					if (!text || !looksLikeMarkdown(text) || editor!.isActive('codeBlock')) return false;
					editor!.commands.insertContent(text, { contentType: 'markdown' });
					showToast(t('Markdown riconosciuto e formattato'));
					return true;
				},
				handleDrop: (_view, event) => {
					const files = [...(event.dataTransfer?.files ?? [])].filter((f) => f.type.startsWith('image/'));
					if (!files.length) return false;
					event.preventDefault();
					void addImages(files);
					return true;
				},
				handleClick: (_view, _pos, event) => {
					const a = (event.target as HTMLElement).closest('a');
					if (a && (event.ctrlKey || event.metaKey)) {
						openExternal(a.getAttribute('href') ?? '');
						return true;
					}
					return false;
				}
			},
			// parte solo per le modifiche dell'utente: aprire una nota non la riscrive
			onUpdate: ({ editor: e }) => {
				part.md = e.getMarkdown();
				empty = e.isEmpty;
				onchange();
			},
			onFocus: ({ editor: e }) => onfocus(e),
			onSelectionUpdate: () => onstate(),
			onTransaction: () => onstate()
		});
		return () => editor?.destroy();
	});
</script>

<div bind:this={host} class="relative" data-empty={empty ? placeholder : undefined}></div>
