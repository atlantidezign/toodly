// Personalizza il progetto Android generato da `npm run tauri android init` (src-tauri/gen/ è ignorato da git
// e viene ricreato da quel comando): icone dell'app, schermata protetta per il vault, numero delle novità sull'icona, niente backup su Google
// e regole R8 per le build di release.
// Si esegue dopo ogni `tauri android init`:   npm run android:setup
// È idempotente: si può rilanciare senza danni.
import { cpSync, existsSync, mkdirSync, readFileSync, writeFileSync, readdirSync, statSync } from 'node:fs';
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

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.util.Base64
import android.view.WindowManager
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import java.io.ByteArrayOutputStream
import org.json.JSONArray
import org.json.JSONObject

class MainActivity : TauriActivity() {
  @Volatile var localNetworkAnswered = true
  val localNetworkRequest = registerForActivityResult(ActivityResultContracts.RequestPermission()) { localNetworkAnswered = true }

  /** Ciò che un'altra app ha condiviso con toodly, finché la pagina non lo prende. */
  @Volatile var shared: Intent? = null
  private var page: WebView? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    keepShared(intent)
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    keepShared(intent)
    page?.evaluateJavascript("window.dispatchEvent(new Event('toodly-share'))", null)
  }

  /** Ogni condivisione vale una volta: riaprendo l'app dalle recenti (o ruotando lo schermo) non si ripete. */
  private fun keepShared(intent: Intent?) {
    if (intent == null) return
    if (intent.action != Intent.ACTION_SEND && intent.action != Intent.ACTION_SEND_MULTIPLE) return
    if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0 || intent.getBooleanExtra("toodly.taken", false)) return
    shared = Intent(intent)
    intent.putExtra("toodly.taken", true)
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    page = webView
    webView.addJavascriptInterface(ShareBridge(this), "ToodlyShare")
    webView.addJavascriptInterface(SecureBridge(this), "ToodlySecure")
    webView.addJavascriptInterface(LocalNetworkBridge(this), "ToodlyLocalNet")
    webView.addJavascriptInterface(NewsBridge(this), "ToodlyNews")
  }
}

/** «Condividi → toodly»: testo e immagini diventano una nota (src/lib/share.ts). */
class ShareBridge(private val activity: MainActivity) {
  @JavascriptInterface
  fun take(): String {
    val intent = activity.shared ?: return ""
    activity.shared = null
    val out = JSONObject()
    out.put("title", intent.getStringExtra(Intent.EXTRA_SUBJECT) ?: "")
    out.put("text", intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString() ?: "")
    val images = JSONArray()
    for (uri in streams(intent).take(10)) image(uri)?.let { images.put(it) }
    out.put("images", images)
    return out.toString()
  }

  @Suppress("DEPRECATION")
  private fun streams(intent: Intent): List<Uri> =
    if (intent.action == Intent.ACTION_SEND_MULTIPLE) intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM) ?: emptyList()
    else listOfNotNull(intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM))

  /** L'immagine ridotta (lato massimo 1600) come data URL. */
  private fun image(uri: Uri): String? = try {
    val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    activity.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, size) }
    var sample = 1
    while (maxOf(size.outWidth, size.outHeight) / (sample * 2) >= 1600) sample *= 2
    val read = BitmapFactory.Options().apply { inSampleSize = sample }
    var bitmap = activity.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, read) }
    bitmap?.let {
      val k = 1600f / maxOf(it.width, it.height)
      if (k < 1) bitmap = Bitmap.createScaledBitmap(it, (it.width * k).toInt(), (it.height * k).toInt(), true)
    }
    bitmap?.let {
      val bytes = ByteArrayOutputStream()
      it.compress(Bitmap.CompressFormat.JPEG, 82, bytes)
      "data:image/jpeg;base64," + Base64.encodeToString(bytes.toByteArray(), Base64.NO_WRAP)
    }
  } catch (e: Exception) {
    null
  }
}

/** Da Android 17 per raggiungere il PC in rete locale serve un permesso dato dall'utente: senza, la connessione scade. */
class LocalNetworkBridge(private val activity: MainActivity) {
  private val permission = "android.permission.ACCESS_LOCAL_NETWORK"
  private var lock: WifiManager.MulticastLock? = null

  /** Senza questo blocco Android scarta le risposte mDNS con cui si ritrova il PC: lo si tiene solo mentre serve. */
  @JavascriptInterface
  @Synchronized
  fun multicast(on: Boolean) {
    val held = lock ?: (activity.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager)
      ?.createMulticastLock("toodly")?.apply { setReferenceCounted(true) }?.also { lock = it } ?: return
    if (on) held.acquire() else if (held.isHeld) held.release()
  }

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

/**
 * Novità dalla sincronizzazione: Android non permette di scrivere un numero sull'icona, lo ricava il launcher dalle
 * notifiche attive. Una sola notifica, senza suono, porta il numero e sparisce quando tutto è stato visto.
 */
class NewsBridge(private val activity: MainActivity) {
  private val channelId = "toodly-sync-news"

  @JavascriptInterface
  fun set(count: Int, channel: String, title: String, body: String) {
    val manager = activity.getSystemService(NotificationManager::class.java) ?: return
    if (count <= 0) {
      manager.cancel(channelId, 1)
      return
    }
    // importanza normale ma muta: le notifiche «silenziose» su alcuni launcher non danno il numero
    manager.createNotificationChannel(
      NotificationChannel(channelId, channel, NotificationManager.IMPORTANCE_DEFAULT).apply {
        setSound(null, null)
        enableVibration(false)
        setShowBadge(true)
      }
    )
    val launch = activity.packageManager.getLaunchIntentForPackage(activity.packageName) ?: return
    val open = PendingIntent.getActivity(activity, 0, launch, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    manager.notify(
      channelId,
      1,
      Notification.Builder(activity, channelId)
        .setSmallIcon(R.drawable.ic_toodly_news)
        .setContentTitle(title)
        .setContentText(body)
        .setContentIntent(open)
        .setNumber(count)
        .setOnlyAlertOnce(true)
        .build()
    )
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
// icona della notifica: il segno di spunta in un colore solo (Android ne usa la sagoma)
mkdirSync(join(app, 'res', 'drawable'), { recursive: true });
writeFileSync(
	join(app, 'res', 'drawable', 'ic_toodly_news.xml'),
	`<vector xmlns:android="http://schemas.android.com/apk/res/android" android:width="24dp" android:height="24dp" android:viewportWidth="24" android:viewportHeight="24">
    <path android:fillColor="#FFFFFFFF" android:pathData="M9,16.2L4.8,12l-1.4,1.4L9,19 21,7l-1.4,-1.4z" />
</vector>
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
// «Condividi → toodly»: l'app compare tra le destinazioni di testo e immagini, sempre nella stessa attività
man = readFileSync(manPath, 'utf8');
if (!man.includes('android.intent.action.SEND')) {
	const activity = /<activity\b[^>]*android:name="\.MainActivity"[^>]*>/.exec(man)?.[0];
	if (!activity) throw new Error('MainActivity non trovata in AndroidManifest.xml');
	const tag = activity.includes('android:launchMode') ? activity : activity.replace('<activity', '<activity\n            android:launchMode="singleTask"');
	man = man.replace(
		activity,
		`${tag}
            <intent-filter>
                <action android:name="android.intent.action.SEND" />
                <action android:name="android.intent.action.SEND_MULTIPLE" />
                <category android:name="android.intent.category.DEFAULT" />
                <data android:mimeType="text/plain" />
                <data android:mimeType="image/*" />
            </intent-filter>`
	);
	writeFileSync(manPath, man);
}
// mDNS: serve per ritrovare il PC quando cambia indirizzo
man = readFileSync(manPath, 'utf8');
if (!man.includes('CHANGE_WIFI_MULTICAST_STATE')) {
	man = man.replace('<application', '<uses-permission android:name="android.permission.CHANGE_WIFI_MULTICAST_STATE" />\n\n    <application');
	writeFileSync(manPath, man);
}
// promemoria programmati all'ora esatta (Android 12+): senza, il sistema li rimanda anche di molti minuti
man = readFileSync(manPath, 'utf8');
if (!man.includes('USE_EXACT_ALARM')) {
	man = man.replace(
		'<application',
		'<uses-permission android:name="android.permission.USE_EXACT_ALARM" />\n    <uses-permission android:name="android.permission.SCHEDULE_EXACT_ALARM" android:maxSdkVersion="32" />\n\n    <application'
	);
	writeFileSync(manPath, man);
}
console.log('manifest aggiornato (allowBackup=false, rete locale, condivisione, promemoria)');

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
