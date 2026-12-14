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
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption

@InvokeArg
internal class ProfileArgs {
    var yaml: String = ""
}

@TauriPlugin
class AndroidVpnPlugin(private val activity: Activity) : Plugin(activity) {
    private val profile: File get() = File(activity.filesDir, "profile.yaml")
    private var consentActivity: Activity? = null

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
        if (consentActivity != null || JingVpnService.busy || JingVpnService.connected) {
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
    fun importProfile(invoke: Invoke) = activity.runOnUiThread {
        if (!profileEditable(invoke)) return@runOnUiThread
        val scratch = File(activity.filesDir, "profile.new")
        try {
            val data = invoke.parseArgs(ProfileArgs::class.java).yaml.toByteArray()
            if (data.isEmpty() || data.size > 1_048_576) {
                invoke.reject("Select a non-empty YAML profile under 1 MiB.")
                return@runOnUiThread
            }
            FileOutputStream(scratch).use { it.write(data); it.fd.sync() }
            Files.move(scratch.toPath(), profile.toPath(), StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE)
            clearError()
            resolve(invoke)
        } catch (_: IOException) {
            invoke.reject("Unable to write the local profile.")
        } finally {
            scratch.delete()
        }
    }

    @Command
    fun resetProfile(invoke: Invoke) = activity.runOnUiThread {
        if (!profileEditable(invoke)) return@runOnUiThread
        try {
            Files.deleteIfExists(profile.toPath())
            clearError()
            resolve(invoke)
        } catch (_: IOException) {
            invoke.reject("Unable to remove the local profile.")
        }
    }

    private fun profileEditable(invoke: Invoke): Boolean {
        if (consentActivity == null && !JingVpnService.busy && !JingVpnService.connected) return true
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
        result.put("profile", if (profile.isFile) "local" else "direct")
        if (state == "error") JingVpnService.error?.let { result.put("error", it) }
        invoke.resolve(result)
    }
}
