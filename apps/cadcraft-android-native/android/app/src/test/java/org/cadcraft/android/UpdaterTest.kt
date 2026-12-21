package org.cadcraft.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class UpdaterTest {
    private val sha = "cc4231" + "0".repeat(53) + "36ca7"
    private val good = """{"versionCode": 2173, "versionName": "2173-a62cfe0", "apk": "cadcraft-lamb-2173.apk", "sha256": "$sha", "size": 20972668}"""

    @Test
    fun parsesAGoodManifest() {
        assertEquals(
            Manifest(2173, "2173-a62cfe0", "cadcraft-lamb-2173.apk", sha, 20972668),
            Updater.parseManifest(good)
        )
    }

    @Test
    fun aManifestMissingAFieldIsNull() {
        assertNull(Updater.parseManifest("""{"versionCode": 2173, "versionName": "x", "apk": "a.apk", "size": 5}"""))
        assertNull(Updater.parseManifest("not json"))
        assertNull(Updater.parseManifest(good.replace("cadcraft-lamb-2173.apk", "../evil.apk")))
    }

    @Test
    fun isNewerBothWays() {
        val m = Updater.parseManifest(good)!!
        assertTrue(Updater.isNewer(2172, m))
        assertFalse(Updater.isNewer(2173, m))
        assertFalse(Updater.isNewer(2200, m))
    }

    @Test
    fun apkUrlIsBesideTheManifest() {
        val m = Updater.parseManifest(good)!!
        assertEquals(
            "https://bytescope.com/lamb-android/cadcraft-lamb-2173.apk",
            Updater.apkUrl(Updater.MANIFEST_URL, m)
        )
    }

    @Test
    fun sha256OfAKnownFile() {
        val f = File.createTempFile("updater", ".bin")
        try {
            f.writeText("abc")
            assertEquals(
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
                Updater.sha256Hex(f)
            )
        } finally {
            f.delete()
        }
    }
}
