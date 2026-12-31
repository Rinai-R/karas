package dev.karas.ports

import androidx.core.os.bundleOf
import expo.modules.kotlin.functions.Coroutine
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import java.util.concurrent.Executors
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.withContext

class PortsModule : Module() {
  private val ports = Ports { port, id -> sendEvent("connection", bundleOf("port" to port, "id" to id)) }
  // Each connection waits on one of its own.
  private val threads = Executors.newCachedThreadPool().asCoroutineDispatcher()

  override fun definition() = ModuleDefinition {
    Name("KarasPorts")
    Events("connection")

    AsyncFunction("listen") Coroutine { port: Int -> withContext(threads) { ports.listen(port) } }
    Function("unlisten") { port: Int -> ports.unlisten(port) }
    AsyncFunction("read") Coroutine { id: Int -> withContext(threads) { ports.read(id) } }
    AsyncFunction("write") Coroutine { id: Int, bytes: ByteArray ->
      withContext(threads) { ports.write(id, bytes) }
    }
    Function("close") { id: Int -> ports.close(id) }

    OnDestroy {
      ports.closeAll()
      threads.close()
    }
  }
}
