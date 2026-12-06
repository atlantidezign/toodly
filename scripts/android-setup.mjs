// Personalizza il progetto Android generato da `npm run tauri android init` (src-tauri/gen/ è ignorato da git
// e viene ricreato da quel comando): icone dell'app, schermata protetta per il vault, niente backup su Google
// e regole R8 per le build di release.
// Si esegue dopo ogni `tauri android init`:   npm run android:setup
// È idempotente: si può rilanciare senza danni.
import { cpSync, existsSync, readFileSync, writeFileSync, readdirSync, statSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const tauri = join(root, 'src-tauri');
const app = join(tauri, 'gen', 'android', 'app', 'src', 'main');
if (!existsSync(app)) {
	console.error('Progetto Android non trovato: esegui prima `npm run tauri android init`.');
	process.exit(1);
}

// 1. icone (stesso segno di spunta del desktop; i file sono in src-tauri/icons/android)
cpSync(join(tauri, 'icons', 'android'), join(app, 'res'), { recursive: true });
console.log('icone copiate');

// 2. MainActivity: ponte JavaScript `ToodlySecure.set(true|false)` per FLAG_SECURE (nessuno screenshot nel vault)
function find(dir, name) {
	for (const f of readdirSync(dir)) {
		const p = join(dir, f);
		if (statSync(p).isDirectory()) {
			const r = find(p, name);
			if (r) return r;
		} else if (f === name) return p;
	}
	return null;
}
const mainPath = find(join(app, 'java'), 'MainActivity.kt');
if (!mainPath) throw new Error('MainActivity.kt non trovata');
const pkg = /^package\s+([\w.]+)/m.exec(readFileSync(mainPath, 'utf8'))?.[1];
writeFileSync(
	mainPath,
	`package ${pkg}

import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts

class MainActivity : TauriActivity() {
  @Volatile var localNetworkAnswered = true
  val localNetworkRequest = registerForActivityResult(ActivityResultContracts.RequestPermission()) { localNetworkAnswered = true }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    webView.addJavascriptInterface(SecureBridge(this), "ToodlySecure")
    webView.addJavascriptInterface(LocalNetworkBridge(this), "ToodlyLocalNet")
  }
}

/** Da Android 17 per raggiungere il PC in rete locale serve un permesso dato dall'utente: senza, la connessione scade. */
class LocalNetworkBridge(private val activity: MainActivity) {
  private val permission = "android.permission.ACCESS_LOCAL_NETWORK"

  @JavascriptInterface
  fun granted(): Boolean =
    Build.VERSION.SDK_INT < 37 || activity.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED

  @JavascriptInterface
  fun answered(): Boolean = activity.localNetworkAnswered

  @JavascriptInterface
  fun request() {
    activity.localNetworkAnswered = false
    activity.runOnUiThread { activity.localNetworkRequest.launch(permission) }
  }
}

/** Permette alla schermata del vault di nascondere l'app da screenshot e anteprima delle app recenti. */
class SecureBridge(private val activity: MainActivity) {
  @JavascriptInterface
  fun set(on: Boolean) {
    activity.runOnUiThread {
      if (on) activity.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
      else activity.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
    }
  }
}
`
);
console.log('MainActivity.kt aggiornata');

// 3. manifest: il vault cifrato non va nel backup di Google
const manPath = join(app, 'AndroidManifest.xml');
let man = readFileSync(manPath, 'utf8');
if (!man.includes('android:allowBackup')) {
	man = man.replace('<application', '<application\n        android:allowBackup="false"');
	writeFileSync(manPath, man);
}
// Android 17: permesso per la sincronizzazione in rete locale (richiesto all'utente da MainActivity)
man = readFileSync(manPath, 'utf8');
if (!man.includes('ACCESS_LOCAL_NETWORK')) {
	man = man.replace('<application', '<uses-permission android:name="android.permission.ACCESS_LOCAL_NETWORK" />\n\n    <application');
	writeFileSync(manPath, man);
}
console.log('manifest aggiornato (allowBackup=false, rete locale)');

// 4. R8 (build di release): regole in più; Gradle include tutti i file *.pro della cartella `app`
writeFileSync(
	join(tauri, 'gen', 'android', 'app', 'proguard-toodly.pro'),
	`# toodly: scritto da scripts/android-setup.mjs.
# ML Kit (lettura dei QR) crea queste classi per riflessione: R8, nelle build di release, ne toglieva
# il costruttore e l'app si chiudeva appena aperta la fotocamera.
-keep class * implements com.google.firebase.components.ComponentRegistrar {
    public <init>();
}
`
);
console.log('regole R8 scritte (proguard-toodly.pro)');
