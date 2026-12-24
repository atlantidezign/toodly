<script lang="ts" module>
	/** La penna comanda sul palmo: mentre tocca (e per un attimo dopo) le dita non disegnano. */
	const PALM_MS = 600;
	let penAt = 0;
	let penDown = false;
</script>

<script lang="ts">
	import { Trash2 } from '@lucide/svelte';
	import { t } from '../../i18n.svelte';
	import { theme } from '../../theme.svelte';
	import { strokeHit, type DrawPart, type Stroke } from '../../memodoc';
	import { paintSegment, paintStroke } from '../../memocanvas';

	export interface Tool {
		kind: 'pen' | 'hl' | 'er';
		ink: string;
		width: number;
	}

	let {
		part,
		tool,
		active,
		scroller,
		onbefore,
		onchange,
		onfocus,
		onremove
	}: {
		part: DrawPart;
		tool: Tool;
		active: boolean;
		scroller: HTMLElement | undefined;
		/** subito prima di cambiare i tratti (per l'annulla) */
		onbefore: () => void;
		onchange: () => void;
		onfocus: () => void;
		onremove: () => void;
	} = $props();

	let canvas: HTMLCanvasElement;
	let wrap: HTMLDivElement;
	let width = $state(0);
	let scale = 1;

	const ink = () => getComputedStyle(wrap).color;

	function paint() {
		if (!canvas || !width) return;
		scale = Math.min(1, width / part.w);
		const r = Math.min(3, window.devicePixelRatio || 1);
		canvas.style.height = part.h * scale + 'px';
		canvas.width = Math.round(width * r);
		canvas.height = Math.round(part.h * scale * r);
		const g = canvas.getContext('2d')!;
		g.scale(r * scale, r * scale);
		g.lineCap = g.lineJoin = 'round';
		const color = ink();
		for (const s of part.s) paintStroke(g, s, color);
	}

	$effect(() => {
		// ridipinge quando cambiano i tratti (annulla), le misure o il tema
		void [part, width, theme.value, theme.style];
		requestAnimationFrame(paint);
	});

	$effect(() => {
		const ro = new ResizeObserver(() => (width = wrap.clientWidth));
		ro.observe(wrap);
		return () => ro.disconnect();
	});

	const point = (e: PointerEvent): [number, number, number] => {
		const r = canvas.getBoundingClientRect();
		const round = (v: number) => Math.round(v * 10) / 10;
		const pressure = e.pointerType === 'pen' ? Math.round((e.pressure || 0.05) * 100) / 100 : 0.5;
		return [round((e.clientX - r.left) / scale), round((e.clientY - r.top) / scale), pressure];
	};

	/** tratto in corso; `before` serve ad annullarlo se era il palmo o l'inizio di uno scorrimento */
	let current: { id: number; type: string; stroke: Stroke | null; erasing: boolean; started: number; before: Stroke[] } | null = null;
	/** dita appoggiate (per scorrere con due) */
	const touches = new Map<number, number>();
	let scrolling = false;

	function cancel() {
		if (!current) return;
		part.s = current.before;
		current = null;
		paint();
	}

	function rub(x: number, y: number) {
		const left = part.s.filter((s) => !strokeHit(s, x, y, 9 / scale));
		if (left.length !== part.s.length) {
			part.s = left;
			paint();
		}
	}

	function down(e: PointerEvent) {
		if (e.pointerType === 'mouse' && e.button !== 0) return;
		e.preventDefault();
		onfocus();
		if (e.pointerType === 'pen') {
			penDown = true;
			penAt = Date.now();
			// un tocco cominciato un attimo prima della punta era il palmo
			if (current?.type === 'touch' && Date.now() - current.started < PALM_MS) cancel();
		}
		if (e.pointerType === 'touch') {
			touches.set(e.pointerId, e.clientY);
			if (penDown || Date.now() - penAt < PALM_MS) return;
			if (touches.size > 1) {
				scrolling = true;
				cancel();
				return;
			}
		}
		if (current) return;
		canvas.setPointerCapture(e.pointerId);
		const erasing = tool.kind === 'er' || (e.buttons & 32) !== 0;
		const before = part.s;
		onbefore();
		const [x, y, p] = point(e);
		current = { id: e.pointerId, type: e.pointerType, stroke: null, erasing, started: Date.now(), before };
		if (erasing) return rub(x, y);
		const stroke: Stroke = { c: tool.ink, w: tool.kind === 'hl' ? tool.width * 5 : tool.width, ...(tool.kind === 'hl' ? { h: 1 as const } : {}), p: [x, y, p] };
		part.s = [...before, stroke];
		current.stroke = stroke;
		paint();
	}

	function move(e: PointerEvent) {
		if (e.pointerType === 'pen') penAt = Date.now();
		if (e.pointerType === 'touch' && touches.has(e.pointerId)) {
			const last = touches.get(e.pointerId)!;
			touches.set(e.pointerId, e.clientY);
			if (scrolling) {
				if (scroller) scroller.scrollTop -= (e.clientY - last) / Math.max(1, touches.size);
				return;
			}
		}
		if (!current || current.id !== e.pointerId) return;
		const list = e.getCoalescedEvents?.() ?? [];
		for (const ev of list.length ? list : [e]) {
			const [x, y, p] = point(ev);
			if (current.erasing) {
				rub(x, y);
				continue;
			}
			const s = current.stroke!;
			const n = s.p.length;
			if (Math.hypot(x - s.p[n - 3], y - s.p[n - 2]) < 1) continue;
			s.p.push(x, y, Math.round((s.p[n - 1] * 0.6 + p * 0.4) * 100) / 100);
			// vicino al fondo il foglio si allunga
			if (y > part.h - 34) {
				part.h = Math.round(y + 130);
				paint();
			} else if (s.h) paint();
			else {
				const g = canvas.getContext('2d')!;
				g.strokeStyle = s.c === 'ink' ? ink() : s.c;
				paintSegment(g, s, s.p.length / 3 - 1);
			}
		}
	}

	function up(e: PointerEvent) {
		if (e.pointerType === 'pen') {
			penDown = false;
			penAt = Date.now();
		}
		touches.delete(e.pointerId);
		if (!touches.size) scrolling = false;
		if (!current || current.id !== e.pointerId) return;
		const s = current.stroke;
		if (s) {
			let right = 0;
			for (let i = 0; i < s.p.length; i += 3) right = Math.max(right, s.p[i]);
			// il foglio resta largo quanto serve ai tratti
			part.w = Math.max(part.w, Math.ceil(Math.min(width / scale, right + 6)));
		}
		current = null;
		paint();
		onchange();
	}
</script>

<div bind:this={wrap} class="draw relative my-2 rounded-xl border border-dashed text-fg {active ? 'border-accent' : 'border-border'}">
	<canvas bind:this={canvas} class="block w-full touch-none select-none" aria-label={t('Disegno')} onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up}></canvas>
	<button class="icon-btn absolute top-1 right-1 opacity-60 hover:opacity-100" aria-label={t('Togli questo disegno')} title={t('Togli questo disegno')} onclick={onremove}><Trash2 size={14} /></button>
</div>
