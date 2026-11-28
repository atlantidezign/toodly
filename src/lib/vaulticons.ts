/** Icone selezionabili per le voci del vault: solo icone incluse nell'app (nessun favicon scaricato dalla rete). */
import { KeyRound, Globe, Mail, CreditCard, Server, Landmark, ShoppingCart, Gamepad2, Briefcase, Wifi, Smartphone, Cloud, Code, Shield, Heart, Plane, Film, GraduationCap } from '@lucide/svelte';

export const VAULT_ICONS = {
	key: KeyRound,
	globe: Globe,
	mail: Mail,
	card: CreditCard,
	server: Server,
	bank: Landmark,
	shop: ShoppingCart,
	game: Gamepad2,
	work: Briefcase,
	wifi: Wifi,
	phone: Smartphone,
	cloud: Cloud,
	code: Code,
	shield: Shield,
	heart: Heart,
	travel: Plane,
	media: Film,
	school: GraduationCap
} as const;

export const VAULT_COLORS = ['#6366f1', '#8b5cf6', '#ec4899', '#ef4444', '#f59e0b', '#10b981', '#06b6d4', '#64748b'];

export function vaultIcon(name: string | null | undefined) {
	return (name && (VAULT_ICONS as Record<string, typeof KeyRound>)[name]) || KeyRound;
}
