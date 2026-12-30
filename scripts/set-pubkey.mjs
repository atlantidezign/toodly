// Writes the public key printed by `tauri signer generate` (the .pub file) into
// src-tauri/tauri.conf.json as plugins.updater.pubkey.
// Usage: node scripts/set-pubkey.mjs <path to toodly.key.pub>
import { existsSync, readFileSync, writeFileSync } from 'node:fs';

const file = process.argv[2];
if (!file || !existsSync(file)) {
	console.error('Usage: node scripts/set-pubkey.mjs <path to the .pub file>');
	process.exit(1);
}
const pubkey = readFileSync(file, 'utf8').trim().replace(/\s+/g, '');
if (!/^[A-Za-z0-9+/=]{40,}$/.test(pubkey)) {
	console.error('That does not look like a Tauri public key (expected one base64 line).');
	process.exit(1);
}
const target = new URL('../src-tauri/tauri.conf.json', import.meta.url);
const text = readFileSync(target, 'utf8');
const pattern = /("pubkey"\s*:\s*)"[^"]*"/;
if (!pattern.test(text)) {
	console.error('plugins.updater.pubkey not found in tauri.conf.json.');
	process.exit(1);
}
writeFileSync(target, text.replace(pattern, `$1"${pubkey}"`));
console.log('Public key written to src-tauri/tauri.conf.json (plugins.updater.pubkey).');
