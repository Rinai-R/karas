import ExpoModulesCore

public final class PortsModule: Module {
  private lazy var ports = Ports { [weak self] port, id in
    self?.sendEvent("connection", ["port": port, "id": id])
  }

  public func definition() -> ModuleDefinition {
    Name("KarasPorts")
    Events("connection")

    AsyncFunction("listen") { (port: Int) async throws -> Int in
      try await withCheckedThrowingContinuation { done in
        self.ports.listen(port) { done.resume(with: $0) }
      }
    }
    Function("unlisten") { (port: Int) in self.ports.unlisten(port) }
    AsyncFunction("read") { (id: Int) async -> Data? in
      await withCheckedContinuation { done in
        self.ports.read(id) { done.resume(returning: $0) }
      }
    }
    AsyncFunction("write") { (id: Int, bytes: Data) async in
      await withCheckedContinuation { done in
        self.ports.write(id, bytes) { done.resume() }
      }
    }
    Function("close") { (id: Int) in self.ports.close(id) }

    OnDestroy { self.ports.closeAll() }
  }
}
