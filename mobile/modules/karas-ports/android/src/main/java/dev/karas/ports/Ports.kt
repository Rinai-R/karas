package dev.karas.ports

import java.io.IOException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger
import java.util.zip.Inflater
import kotlin.concurrent.thread

private const val PIECE = 32 * 1024

/** Ports of the phone's own 127.0.0.1, and the connections to them. Everything here waits, so it
 * belongs on a thread of its own. */
class Ports(private val connected: (port: Int, id: Int) -> Unit) {
  private class Connection(val socket: Socket) {
    val buffer = ByteArray(PIECE)
    // What comes from the computer is compressed, without the header of zlib.
    val inflater = Inflater(true)
  }

  private val listeners = ConcurrentHashMap<Int, ServerSocket>()
  private val connections = ConcurrentHashMap<Int, Connection>()
  private val last = AtomicInteger()

  /** Listens on `wanted`, or on any other port if that isn't free. */
  fun listen(wanted: Int): Int {
    val server = open(wanted) ?: open(0) ?: throw IOException("no port is free")
    val port = server.localPort
    listeners[port] = server
    thread(name = "karas-port-$port", isDaemon = true) {
      while (true) {
        val socket = try {
          server.accept()
        } catch (_: IOException) {
          break
        }
        socket.tcpNoDelay = true
        val id = last.incrementAndGet()
        connections[id] = Connection(socket)
        connected(port, id)
      }
    }
    return port
  }

  private fun open(port: Int): ServerSocket? {
    val server = ServerSocket()
    return try {
      server.reuseAddress = true
      server.bind(InetSocketAddress(InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1)), port), 64)
      server
    } catch (_: IOException) {
      server.close()
      null
    } catch (_: SecurityException) {
      server.close()
      null
    }
  }

  fun unlisten(port: Int) {
    listeners.remove(port)?.close()
  }

  /** What the web view says next. Nothing once it is done. */
  fun read(id: Int): ByteArray? {
    val connection = connections[id] ?: return null
    val length = try {
      connection.socket.getInputStream().read(connection.buffer)
    } catch (_: IOException) {
      -1
    }
    return if (length < 0) null else connection.buffer.copyOf(length)
  }

  /** Gives the web view what was said, and returns once it has taken it. */
  fun write(id: Int, bytes: ByteArray) {
    val connection = connections[id] ?: return
    val inflated = ByteArray(PIECE)
    try {
      val out = connection.socket.getOutputStream()
      connection.inflater.setInput(bytes)
      while (true) {
        val length = connection.inflater.inflate(inflated)
        if (length == 0) {
          break
        }
        out.write(inflated, 0, length)
      }
    } catch (_: IOException) {
      // It is told by `read`.
    }
  }

  fun close(id: Int) {
    val connection = connections.remove(id) ?: return
    try {
      connection.socket.close()
    } catch (_: IOException) {
      // It was closed already.
    }
  }

  fun closeAll() {
    listeners.keys.forEach(::unlisten)
    connections.keys.forEach(::close)
  }
}
