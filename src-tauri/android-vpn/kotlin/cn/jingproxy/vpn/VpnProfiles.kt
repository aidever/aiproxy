package cn.jingproxy.vpn

import android.content.Context
import app.tauri.plugin.JSObject
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.util.UUID
import java.security.MessageDigest

internal class StaleReview : IOException()
internal class ReviewRecoveryFailed(cause: Throwable) : IOException("Rule recovery failed", cause)

internal class VpnProfiles(context: Context) {
    private val root = context.filesDir
    private val profileDir = File(root, "profiles")
    private val active = File(root, "vpn-active")
    private val legacy = File(root, "profile.yaml")

    private fun validId(id: String) = ID.matches(id)

    private fun record(id: String): File {
        if (!validId(id)) throw IOException("Invalid profile ID")
        return File(profileDir, "$id.json")
    }

    private fun saved(id: String): JSONObject = JSONObject(record(id).readText())

    fun manifest(): JSObject {
        val current = active.takeIf { it.isFile }?.readText()?.takeIf(::validId)
        val profiles = JSONArray()
        val files = profileDir.listFiles().orEmpty()
            .filter { it.isFile && it.extension == "json" && validId(it.nameWithoutExtension) }
            .sortedByDescending { it.lastModified() }
            .take(32)
        for (file in files) {
            val value = saved(file.nameWithoutExtension)
            profiles.put(JSObject()
                .put("id", file.nameWithoutExtension)
                .put("name", value.getString("name"))
                .put("remote", value.has("url")))
        }
        return JSObject().put("active", current).put("profiles", profiles)
    }

    fun save(name: String, yaml: String, url: String?, previous: String? = null): JSObject {
        val id = previous ?: UUID.randomUUID().toString()
        val file = record(id)
        if (previous == null && profileDir.listFiles().orEmpty().count { it.extension == "json" } >= 32) {
            throw IOException("Profile limit reached")
        }
        val bytes = yaml.toByteArray()
        if (bytes.isEmpty() || bytes.size > LIMIT || name.isBlank() || name.length > 120) {
            throw IOException("Invalid profile")
        }
        if (previous != null && !file.isFile) throw IOException("Unknown profile")
        val old = if (previous == null) null else saved(previous)
        val version = if (old != null && old.getString("yaml") == yaml) old.optString("version", "initial")
            else UUID.randomUUID().toString()
        val value = JSONObject().put("name", name).put("yaml", yaml).put("url", url).put("version", version)
        atomic(file, value.toString().toByteArray())
        if (previous == null) {
            try {
                atomic(active, id.toByteArray())
            } catch (e: IOException) {
                file.delete()
                throw e
            }
        }
        return manifest()
    }

    fun activate(id: String): JSObject {
        if (!record(id).isFile) throw IOException("Unknown profile")
        atomic(active, id.toByteArray())
        return manifest()
    }

    fun subscription(id: String): JSObject {
        val value = saved(id)
        if (!value.has("url")) throw IOException("Not a subscription")
        return JSObject().put("name", value.getString("name")).put("url", value.getString("url"))
    }

    fun remove(id: String): JSObject {
        val file = record(id)
        if (!file.isFile) throw IOException("Unknown profile")
        if (active.isFile && active.readText() == id) reset()
        Files.delete(file.toPath())
        Files.deleteIfExists(overlayFile(id).toPath())
        return manifest()
    }

    fun reset() {
        Files.deleteIfExists(active.toPath())
        Files.deleteIfExists(legacy.toPath())
    }

    private fun overlayFile(id: String): File {
        if (!validId(id)) throw IOException("Invalid profile ID")
        return File(profileDir, "$id.review")
    }

    fun reviewState(): JSObject {
        val epoch = JingVpnService.epoch
        val generation = JingVpnService.reviewGeneration
        if (!JingVpnService.connected || JingVpnService.busy || epoch == null || generation == null || !active.isFile)
            throw IOException("Activate an imported profile and start VPN first")
        val id = active.readText()
        val record = saved(id)
        val source = record.getString("yaml")
        val digest = digest(source, record.optString("version", "initial"))
        return JSObject().put("profileId", id).put("epoch", epoch)
            .put("reviewGeneration", generation).put("sourceDigest", digest).put("source", source)
            .put("overlay", overlay(id, digest) ?: JSONArray())
    }

    fun replaceReview(input: ReviewedRulesArgs): JSObject {
        val before = reviewState()
        val id = before.getString("profileId")
        val digest = before.getString("sourceDigest")
        val original = before.getJSONArray("overlay").toString()
        if (input.profileId != id || input.sourceDigest != digest ||
            input.epoch != before.getString("epoch") ||
            input.reviewGeneration != before.getString("reviewGeneration") ||
            JSONArray(input.expected).toString() != original) {
            throw StaleReview()
        }
        if (input.next.size > 128 || input.next.any { it.length > 512 })
            throw IOException("Invalid overlay")
        val next = JSONArray(input.next)
        if (next.toString().toByteArray().size > 60000) throw IOException("Rule overlay is too large")
        val file = overlayFile(id)
        val previous = file.takeIf { it.isFile }?.readBytes()
        if (JingVpnService.engineReplaceReviewedRules(next.toString().toByteArray()) != 0)
            throw IOException("Mihomo validation rejected the overlay")
        var saved = false
        try {
            if (JingVpnService.epoch != input.epoch) throw StaleReview()
            atomic(file, JSONObject().put("sourceDigest", digest).put("overlay", next).toString().toByteArray())
            saved = true
            if (JingVpnService.epoch != input.epoch) throw StaleReview()
        } catch (error: Exception) {
            val restoredDisk = runCatching {
                if (saved) {
                    if (previous == null) Files.deleteIfExists(file.toPath()) else atomic(file, previous)
                }
            }
            val restoredLive = JingVpnService.epoch != input.epoch ||
                JingVpnService.engineReplaceReviewedRules(original.toByteArray()) == 0
            if (!restoredLive || restoredDisk.isFailure)
                throw ReviewRecoveryFailed(restoredDisk.exceptionOrNull() ?: error)
            throw error
        }
        val generation = UUID.randomUUID().toString()
        JingVpnService.reviewGeneration = generation
        return before.put("overlay", next).put("reviewGeneration", generation)
    }

    private fun overlay(id: String, digest: String): JSONArray? {
        val file = overlayFile(id)
        if (!file.isFile) return null
        if (file.length() > 65536L) throw IOException("Invalid rule overlay")
        val value = JSONObject(file.readText())
        return if (value.getString("sourceDigest") == digest) value.getJSONArray("overlay") else null
    }

    private fun digest(source: String, version: String) = MessageDigest.getInstance("SHA-256")
        .digest((version + "\u0000" + source).toByteArray()).joinToString("") { "%02x".format(it) }

    private fun reviewData(): ByteArray? {
        if (!active.isFile) return null
        val id = active.readText()
        val record = saved(id)
        return overlay(id, digest(record.getString("yaml"), record.optString("version", "initial")))?.toString()?.toByteArray()
    }

    private fun data(): ByteArray? {
        if (active.isFile) {
            val text = saved(active.readText()).getString("yaml")
            val bytes = text.toByteArray()
            if (bytes.isEmpty() || bytes.size > LIMIT) throw IOException("Invalid stored profile")
            return bytes
        }
        if (!legacy.isFile) return null
        if (legacy.length() !in 1L..LIMIT.toLong()) throw IOException("Invalid stored profile")
        return legacy.readBytes()
    }

    private fun atomic(destination: File, data: ByteArray) {
        val parent = destination.parentFile ?: throw IOException("Missing private profile directory")
        if (!parent.isDirectory && !parent.mkdirs()) throw IOException("Cannot create private profile directory")
        val tmp = File.createTempFile("vpn-profile-", ".tmp", parent)
        try {
            FileOutputStream(tmp).use { it.write(data); it.fd.sync() }
            Files.move(tmp.toPath(), destination.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
        } finally {
            tmp.delete()
        }
    }

    companion object {
        private const val LIMIT = 1_048_576
        private val ID = Regex("[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}")

        @JvmStatic
        fun readActive(context: Context): ByteArray? = VpnProfiles(context).data()

        @JvmStatic
        fun readReviewedRules(context: Context): ByteArray? = VpnProfiles(context).reviewData()
    }
}
