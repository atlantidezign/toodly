/** Icone e colori selezionabili per le note. */
import { StickyNote, Lightbulb, Ruler, ShoppingCart, Briefcase, BookOpen, Car, House, Heart, Plane, Code, Star, Phone, Music, Utensils, ListChecks, CalendarRange, Flag, Pencil, Lock, Layers, Camera, Gift, Wrench } from '@lucide/svelte';

export const MEMO_ICONS = {
	note: StickyNote,
	idea: Lightbulb,
	ruler: Ruler,
	shop: ShoppingCart,
	work: Briefcase,
	book: BookOpen,
	car: Car,
	home: House,
	heart: Heart,
	travel: Plane,
	code: Code,
	star: Star,
	phone: Phone,
	music: Music,
	food: Utensils,
	list: ListChecks,
	date: CalendarRange,
	flag: Flag,
	pen: Pencil,
	lock: Lock,
	layers: Layers,
	photo: Camera,
	gift: Gift,
	tool: Wrench
} as const;

export { VAULT_COLORS as MEMO_COLORS } from './vaulticons';

export const memoIcon = (name: string) => (MEMO_ICONS as Record<string, typeof StickyNote>)[name] ?? StickyNote;
