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
        val value = JSONObject().put("name", name).put("yaml", yaml).put("url", url)
        if (previous != null && !file.isFile) throw IOException("Unknown profile")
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
        return manifest()
    }

    fun reset() {
        Files.deleteIfExists(active.toPath())
        Files.deleteIfExists(legacy.toPath())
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
    }
}
