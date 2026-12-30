# Updates from the app: signing key and releases

toodly on the PC can update itself. In **Settings → Application → Check**, when a newer release exists, **Install and restart** downloads it from the GitHub release, verifies its signature, installs it and restarts toodly. An open note is saved first; data, settings and windows stay as they are.

Nothing is contacted at startup: toodly talks to GitHub only when you press *Check* or *Install and restart*. The phone app has no updater (install the new APK).

## How it works

1. **Check**: toodly asks the GitHub API for the latest published release of `atlantidezign/toodly` and compares its tag with the running version.
2. **Install**: toodly downloads `latest.json` from that release (`plugins.updater.endpoints` in `src-tauri/tauri.conf.json`). It lists, per platform, the installer URL and its signature. The file is installed only if the signature matches the **public key** in `tauri.conf.json` (`plugins.updater.pubkey`).

When the app cannot install the update itself, the button is **Download** and opens the release page: with no public key in the build, and on Linux for every package except the **AppImage**.

> The public key in the repository belongs to the project owner. If you fork toodly, create your own key pair and change the endpoint in `tauri.conf.json` and `REPO` in `src-tauri/src/update.rs`.

## One-time setup: the signing key

On Windows run `keygen.cmd`. It asks for a password, saves the private key to `%USERPROFILE%\.tauri\toodly.key` and writes the public key into `src-tauri/tauri.conf.json`.

On other systems:

```bash
npx tauri signer generate -w ~/.tauri/toodly.key
node scripts/set-pubkey.mjs ~/.tauri/toodly.key.pub
```

Then:

- **Commit** `src-tauri/tauri.conf.json` (the public key is not secret).
- **Back up** `toodly.key` and remember the password. Without them, installed copies can never update again and need a manual reinstall with a new key.
- **Never** commit the private key (`*.key` is in `.gitignore`).

Only copies built **after** this step can update themselves.

## Publishing a release

1. Bump the version in `package.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`, and give the changelog its `## [x.y.z] - date` section.
2. Build signed.
   - Windows: run `build.cmd`. With the key in place it asks for the password and builds the update files.
   - Other systems:

     ```bash
     export TAURI_SIGNING_PRIVATE_KEY=~/.tauri/toodly.key
     export TAURI_SIGNING_PRIVATE_KEY_PASSWORD='your password'
     npm run tauri build -- --config src-tauri/tauri.updater.conf.json
     node scripts/make-latest-json.mjs
     ```

   `tauri.updater.conf.json` only switches on `bundle.createUpdaterArtifacts` (the `.sig` files); it is separate so that a build without a key keeps working.
3. Everything to upload is in **`release/v<version>/`**: installers, `.sig` files and `latest.json`. To ship several systems, run the build on each and collect them in the same folder (the script extends `latest.json`).
4. On GitHub create a release with the tag **`v<version>`** (the URLs in `latest.json` point to it), attach every file of the folder and **publish** it: a draft or pre-release is not "latest". The text can be taken from `node scripts/release-notes.mjs <version>`.

The GitHub Actions workflow does not sign yet: a release built there has no `latest.json`, and the app only offers the download.

## Testing an update

1. Install a signed build of an older version.
2. Publish a newer signed release as above.
3. In the old copy: *Settings → Application → Check* → **Install and restart**. toodly downloads, closes, installs and reopens on the new version (on Windows the installer runs on its own; the MSI asks for confirmation).

## Troubleshooting

| What you see | Cause |
| --- | --- |
| *Download* instead of *Install and restart* | The running copy has an empty public key, or is a Linux package other than the AppImage. |
| *No version has been published* | The repository has no published release. |
| *The latest release has no signed files for this computer yet* | `latest.json` is missing or has no entry for this system. |
| *Update failed* with a signature message | The release was signed with another key, or a `.sig` does not belong to its file. |
| `Missing signature` while building | The build had no key, or `tauri.updater.conf.json` was not passed. |
