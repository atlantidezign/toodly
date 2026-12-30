// Collects the signed bundles of the current version into release/v<version>/ and writes (or
// extends) the updater manifest latest.json there. Run it on every OS you ship for, on the same
// output folder: each run adds its own platform. Needs a build made with the signing key
// (build.cmd does it): every bundle must have its .sig. See docs/UPDATES.md.
// Usage: node scripts/make-latest-json.mjs
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { arch } from 'node:os';
import { basename, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const { version } = JSON.parse(readFileSync(join(root, 'src-tauri', 'tauri.conf.json'), 'utf8'));
const repo = 'atlantidezign/toodly';
const bundleDir = join(root, 'src-tauri', 'target', 'release', 'bundle');
const outDir = join(root, 'release', `v${version}`);
const cpu = { x64: 'x86_64', arm64: 'aarch64', ia32: 'i686' }[arch()] ?? arch();

// Older builds stay in the bundle folder: only the files of this version count
// (the macOS .app.tar.gz has no version in its name).
const list = (dir, suffix, versioned = true) => {
	const path = join(bundleDir, dir);
	if (!existsSync(path)) return [];
	return readdirSync(path)
		.filter((f) => f.endsWith(suffix) && (!versioned || f.includes(`_${version}_`) || f.includes(`-${version}-`)))
		.map((f) => join(path, f));
};

// Manifest key → file the updater downloads. The key with the package type is the one a copy
// installed from that package asks for; the plain key is the fallback.
const nsis = list('nsis', '-setup.exe')[0];
const updaters = {
	[`windows-${cpu}`]: nsis,
	[`windows-${cpu}-nsis`]: nsis,
	[`windows-${cpu}-msi`]: list('msi', '.msi')[0],
	[`linux-${cpu}`]: list('appimage', '.AppImage')[0],
	[`darwin-${cpu}`]: list('macos', '.app.tar.gz', false)[0]
};
// Other installers worth attaching to the release (not used by the updater).
const extras = [...list('deb', '.deb'), ...list('rpm', '.rpm'), ...list('dmg', '.dmg')];

mkdirSync(outDir, { recursive: true });
const manifestPath = join(outDir, 'latest.json');
let platforms = {};
if (existsSync(manifestPath)) {
	const previous = JSON.parse(readFileSync(manifestPath, 'utf8'));
	if (previous.version === version) platforms = previous.platforms;
}

let found = 0;
for (const [platform, file] of Object.entries(updaters)) {
	if (!file) continue;
	const sig = `${file}.sig`;
	if (!existsSync(sig)) {
		console.error(`Missing signature ${basename(sig)}: build with the signing key (build.cmd, or see docs/UPDATES.md).`);
		process.exit(1);
	}
	const name = basename(file);
	copyFileSync(file, join(outDir, name));
	copyFileSync(sig, join(outDir, `${name}.sig`));
	platforms[platform] = {
		signature: readFileSync(sig, 'utf8').trim(),
		url: `https://github.com/${repo}/releases/download/v${version}/${encodeURIComponent(name)}`
	};
	console.log(`${platform}: ${name}`);
	found++;
}
if (!found) {
	console.error(`No signed bundle of version ${version} in ${bundleDir}. Build with the signing key first.`);
	process.exit(1);
}
for (const file of extras) copyFileSync(file, join(outDir, basename(file)));
writeFileSync(manifestPath, JSON.stringify({ version, pub_date: new Date().toISOString(), platforms }, null, 2) + '\n');
console.log(`\nUpload the files in ${outDir} to the GitHub release tagged v${version}.`);
