package cn.jingproxy.vpn

import android.app.Activity
import android.content.Intent
import android.net.VpnService
import androidx.appcompat.app.AppCompatActivity
import androidx.activity.result.ActivityResult
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.io.IOException
import java.util.concurrent.Executors

@InvokeArg
internal class ProfileArgs {
    var yaml: String = ""
    var name: String = ""
    var url: String? = null
    var id: String? = null
}

@InvokeArg
internal class SelectArgs {
    var group: String = ""
    var member: String = ""
}

@InvokeArg
internal class ReviewedRulesArgs {
    var profileId: String = ""
    var epoch: String = ""
    var sourceDigest: String = ""
    var reviewGeneration: String = ""
    var expected: List<String> = emptyList()
    var next: List<String> = emptyList()
}

private val engineWorker = Executors.newSingleThreadExecutor()

@TauriPlugin
class AndroidVpnPlugin(private val activity: Activity) : Plugin(activity) {
    private val profiles = VpnProfiles(activity.applicationContext)
    private var consentActivity: Activity? = null
    private var profileEditInFlight = false
    private val profileWorker = Executors.newSingleThreadExecutor()

    override fun onDestroy(activity: AppCompatActivity) {
        if (consentActivity === activity) consentActivity = null
    }

    @Command
    fun status(invoke: Invoke) = activity.runOnUiThread { resolve(invoke) }

    @Command
    fun start(invoke: Invoke) = activity.runOnUiThread {
        val origin = presentingActivity(invoke)
        if (origin == null) {
            invoke.reject("VPN permission requires an active window.")
            return@runOnUiThread
        }
        if (profileEditInFlight || consentActivity != null || JingVpnService.busy || JingVpnService.connected) {
            resolve(invoke)
            return@runOnUiThread
        }
        try {
            val consent = VpnService.prepare(origin)
            if (consent == null) {
                startService(invoke)
            } else {
                consentActivity = origin
                startActivityForResult(invoke, consent, "onVpnConsent")
            }
        } catch (_: RuntimeException) {
            consentActivity = null
            invoke.reject("Android could not start the VPN permission flow.")
        }
    }

    @ActivityCallback
    fun onVpnConsent(invoke: Invoke, result: ActivityResult) {
        consentActivity = null
        if (result.resultCode == Activity.RESULT_OK) startService(invoke)
        else resolve(invoke, "cancelled")
    }

    @Command
    fun stop(invoke: Invoke) = activity.runOnUiThread {
        try {
            if (JingVpnService.connected || JingVpnService.busy) {
                activity.startService(Intent(activity, JingVpnService::class.java).setAction(JingVpnService.STOP))
                resolve(invoke, "stopping")
            } else {
                resolve(invoke)
            }
        } catch (_: RuntimeException) {
            invoke.reject("Android could not stop the VPN.")
        }
    }

    @Command
    fun profiles(invoke: Invoke) = activity.runOnUiThread {
        resolveProfiles(invoke, edit = false) { profiles.manifest() }
    }

    @Command
    fun importProfile(invoke: Invoke) = activity.runOnUiThread {
        if (!profileEditable(invoke)) return@runOnUiThread
        val args = invoke.parseArgs(ProfileArgs::class.java)
        resolveProfiles(invoke) { profiles.save(args.name, args.yaml, args.url, args.id) }
    }

    @Command
    fun selectProfile(invoke: Invoke) = activity.runOnUiThread {
        if (!profileEditable(invoke)) return@runOnUiThread
        val id = invoke.parseArgs(ProfileArgs::class.java).id
        resolveProfiles(invoke) {
            val result = if (id == null) {
                profiles.reset()
                profiles.manifest()
            } else profiles.activate(id)
            result
        }
    }

    @Command
    fun removeProfile(invoke: Invoke) = activity.runOnUiThread {
        if (!profileEditable(invoke)) return@runOnUiThread
        val id = invoke.parseArgs(ProfileArgs::class.java).id
        resolveProfiles(invoke) { profiles.remove(id ?: throw IOException()) }
    }

    @Command
    fun readSubscription(invoke: Invoke) = activity.runOnUiThread {
        if (!profileEditable(invoke)) return@runOnUiThread
        val id = invoke.parseArgs(ProfileArgs::class.java).id
        resolveProfiles(invoke, edit = false) { profiles.subscription(id ?: throw IOException()) }
    }

    private fun resolveProfiles(invoke: Invoke, edit: Boolean = true, action: () -> JSObject) {
        if (edit) profileEditInFlight = true
        profileWorker.execute {
            val result = runCatching(action)
            activity.runOnUiThread {
                if (edit) profileEditInFlight = false
                result.onSuccess {
                    if (edit) clearError()
                    invoke.resolve(it)
                }.onFailure { invoke.reject("The requested local profile operation failed.") }
            }
        }
    }

    @Command
    fun rules(invoke: Invoke) = readEngine(invoke, 1)

    @Command
    fun groups(invoke: Invoke) = readEngine(invoke, 2)

    @Command
    fun select(invoke: Invoke) = engineWorker.execute {
        if (!JingVpnService.connected || JingVpnService.busy) {
            invoke.reject("Start the VPN before selecting a proxy.")
            return@execute
        }
        val args = invoke.parseArgs(SelectArgs::class.java)
        val request = JSObject().put("group", args.group).put("member", args.member)
        if (JingVpnService.engineSelect(request.toString().toByteArray()) != 0) {
            invoke.reject("This group cannot select the requested proxy.")
            return@execute
        }
        resolve(invoke)
    }

    private fun readEngine(invoke: Invoke, kind: Int) = engineWorker.execute {
        if (!JingVpnService.connected || JingVpnService.busy) {
            invoke.reject("Start the VPN to read the active Mihomo configuration.")
            return@execute
        }
        val data = JingVpnService.engineSnapshot(kind)
        if (data == null) {
            invoke.reject("The active configuration could not be read.")
            return@execute
        }
        invoke.resolve(JSObject(data.toString(Charsets.UTF_8)))
    }

    @Command
    fun reviewState(invoke: Invoke) = engineWorker.execute {
        try {
            invoke.resolve(profiles.reviewState())
        } catch (_: Exception) {
            invoke.reject("unavailable")
        }
    }

    @Command
    fun publishReview(invoke: Invoke) = activity.runOnUiThread {
        if (profileEditInFlight || !JingVpnService.connected || JingVpnService.busy) {
            invoke.reject("conflict")
            return@runOnUiThread
        }
        profileEditInFlight = true
        engineWorker.execute {
            val result = runCatching { profiles.replaceReview(invoke.parseArgs(ReviewedRulesArgs::class.java)) }
            activity.runOnUiThread {
                profileEditInFlight = false
                result.onSuccess { invoke.resolve(it) }.onFailure {
                    invoke.reject(when (it) {
                        is StaleReview -> "conflict"
                        is ReviewRecoveryFailed -> "runtime_recovery_failed"
                        else -> "rejected"
                    })
                }
            }
        }
    }

    private fun profileEditable(invoke: Invoke): Boolean {
        if (consentActivity == null && !profileEditInFlight && !JingVpnService.busy && !JingVpnService.connected) return true
        invoke.reject("Stop the VPN before changing profiles.")
        return false
    }

    private fun clearError() {
        JingVpnService.state = "idle"
        JingVpnService.error = null
    }

    private fun startService(invoke: Invoke) {
        try {
            activity.startForegroundService(Intent(activity, JingVpnService::class.java).setAction(JingVpnService.START))
            resolve(invoke, "starting")
        } catch (_: RuntimeException) {
            invoke.reject("Android could not start the VPN foreground service.")
        }
    }

    private fun resolve(invoke: Invoke, state: String = JingVpnService.state) {
        val result = JSObject()
        result.put("state", state)
        result.put("profile", if (File(activity.filesDir, "vpn-active").isFile || File(activity.filesDir, "profile.yaml").isFile) "local" else "direct")
        if (state == "error") JingVpnService.error?.let { result.put("error", it) }
        invoke.resolve(result)
    }
}
