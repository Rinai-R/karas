package dev.karas.updates

import expo.modules.kotlin.exception.CodedException
import java.io.File
import java.io.IOException
import java.io.OutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

private const val WAIT = 30_000
private const val TRIES = 5
private const val PAUSE = 2_000L

internal class Refused(code: String, why: String) : CodedException(code, why, null)

/** Java follows no redirect from https to http, so all of it is https. */
private fun connect(url: String): HttpURLConnection {
  if (!url.startsWith("https://")) throw Refused("WRONG", "$url isn't https")
  return (URL(url).openConnection() as HttpURLConnection).apply {
    connectTimeout = WAIT
    readTimeout = WAIT
  }
}

internal fun ask(url: String): String {
  val connection = connect(url)
  try {
    val code = connection.responseCode
    if (code == 403 || code == 429) throw Refused("BUSY", "the server said $code")
    if (code != 200) throw IOException("the server said $code")
    return connection.inputStream.bufferedReader().readText()
  } finally {
    connection.disconnect()
  }
}

/** One download into `file`, for as long as it `goes`. */
internal class Download(
  private val url: String,
  private val size: Long,
  private val sha256: String,
  private val goes: () -> Boolean
) {
  @Volatile private var connection: HttpURLConnection? = null
  private val hash = MessageDigest.getInstance("SHA-256")
  private var got = 0L

  /** Lets go of a connection on which nothing comes. */
  fun interrupt() {
    connection?.disconnect()
  }

  fun into(file: File, tell: (Long) -> Unit) {
    file.outputStream().use { out ->
      var tries = 0
      while (got < size) {
        val before = got
        try {
          goOn(out, tell)
        } catch (error: IOException) {
          if (got > before) tries = 0
          // It breaks when the phone changes its network, or holds the app still in the background.
          if (!goes() || got == 0L || ++tries > TRIES) throw error
          Thread.sleep(PAUSE)
        }
      }
    }
    if (hash.digest().joinToString("") { "%02x".format(it) } != sha256) {
      throw Refused("WRONG", "the sha256 is another one")
    }
  }

  private fun goOn(out: OutputStream, tell: (Long) -> Unit) {
    val connection = connect(url).also { connection = it }
    try {
      connection.setRequestProperty("Accept-Encoding", "identity")
      if (got > 0) connection.setRequestProperty("Range", "bytes=$got-")
      val code = connection.responseCode
      // There is no more of it, but there should be.
      if (code == 416) throw Refused("WRONG", "it ends after $got bytes")
      if (code != if (got > 0) 206 else 200) throw IOException("the server said $code")
      connection.inputStream.use { input ->
        val bytes = ByteArray(64 * 1024)
        var told = got
        while (true) {
          if (!goes()) throw IOException("it was cancelled")
          val count = input.read(bytes)
          if (count < 0) break
          if (got + count > size) throw Refused("WRONG", "it is larger than $size bytes")
          out.write(bytes, 0, count)
          hash.update(bytes, 0, count)
          got += count
          if (got - told >= size / 100) {
            told = got
            tell(got)
          }
        }
      }
    } finally {
      connection.disconnect()
    }
  }
}
